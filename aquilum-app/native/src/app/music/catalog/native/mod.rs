//! Direct provider catalog. Browser is used only for device authorization.
use crate::{i18n::t,ui::{dialog::{DialogAnswer,Modal},editor::{TextAction,TextEditor},
    handle::Handle,search::Placeholder,widgets::Pressed}};
use aquilum_core::music_catalog::{SearchResults,yandex::{Account,Error,VERIFICATION_URL}};
use masonry::{app::RenderRoot,core::{ErasedAction,NewWidget,WidgetId},widgets::Flex};
use std::time::{Duration,Instant};
mod worker; mod card; mod results; mod player;
use akula_music::direct_ipc::{Command,Status};
use worker::{Job,Reply,Request};

const POLL:Duration=Duration::from_millis(100);
#[derive(Clone,Copy)]
enum Action {Configure,ConfigureStream,Login,Authorize,Search,Play(usize),Audio(Command),Logout,Back}

pub(in super::super) struct Page{
    job:Option<Job>, due:Option<Instant>, account:Option<Account>, code:Option<String>,
    result:Option<SearchResults>, query:String, message:&'static str,
    current:Option<String>, playback:Option<Status>, next_status:Option<Instant>,
    position:Option<Handle<crate::ui::widgets::Label>>,
    actions:Vec<(WidgetId,Action)>, field:Option<(Handle<TextEditor>,Handle<Placeholder>)>,
}

impl Page{
    pub(in super::super) fn new()->(NewWidget<Flex>,Self){
        let mut page=Self{job:None,due:None,account:None,code:None,result:None,
            query:String::new(),message:"musicNative.explanation",actions:Vec::new(),field:None,
            current:None,playback:None,next_status:None,position:None};
        (page.build(),page)
    }
    fn rebuild(&mut self,root:&mut RenderRoot,layer:WidgetId){
        let card=self.build();
        root.edit_widget(layer,|mut w|Modal::set_card(&mut w.downcast(),card,&t("musicNative.title")));
        root.focus_on(Some(layer));
    }
    pub(in super::super) fn deadline(&self)->Option<Instant>{[self.due,self.next_status].into_iter().flatten().min()}
    pub(in super::super) fn poll(&mut self,root:&mut RenderRoot,layer:WidgetId,now:Instant){
        if self.due.is_none() && self.next_status.is_some_and(|due|now>=due){
            self.next_status=None;self.send(Request::Audio(Command::Status),self.message);
        }
        if self.due.is_none_or(|due|now<due){return;}
        let Some(reply)=self.job.as_ref().and_then(Job::poll) else{
            self.due=Some(now+POLL);return;
        };
        self.due=None;
        match reply{
            Reply::Code(code)=>{self.code=Some(code);self.message="musicNative.waiting";self.due=Some(now+POLL);}
            Reply::Login(Ok(account))=>{self.account=Some(account);self.code=None;self.message="musicNative.connected";}
            Reply::Login(Err(e))=>{self.reset();self.message=error_key(e);}
            Reply::Search(Ok(result))=>{self.result=Some(result);self.message="musicNative.connected";}
            Reply::Search(Err(e))=>{
                self.result=None;self.message=error_key(e);
                if matches!(e,Error::AccessExpired|Error::AccessDenied|Error::WrongClient){self.reset();}
            }
            Reply::Playback(result)=>{if !self.complete_playback(root,result,now){return;}}
            Reply::Logout(result)=>{self.reset();self.message=if result.is_ok(){"musicNative.signedOut"}else{"musicNative.logoutFailed"};}
            Reply::Disconnected=>{self.reset();self.message="musicNative.failed";}
        }
        self.rebuild(root,layer);
    }
    fn reset(&mut self){self.job=None;self.account=None;self.code=None;self.result=None;self.due=None;self.clear_playback();}
    fn send(&mut self,request:Request,message:&'static str){
        if self.due.is_some(){return;}
        self.next_status=None;
        if self.job.as_ref().is_some_and(|job|job.send(request)){
            self.message=message;self.due=Some(Instant::now()+POLL);
        }else{self.reset();self.message="musicNative.failed";}
    }
    fn search(&mut self){
        if self.account.is_none() || self.due.is_some() || self.current.is_some(){return;}
        let Some(query)=super::valid(&self.query).map(str::to_owned) else{self.message="musicNative.invalid";return;};
        self.result=None;self.send(Request::Search(query),"musicNative.searching");
    }
    pub(in super::super) fn action(&mut self,root:&mut RenderRoot,layer:WidgetId,id:WidgetId,event:&ErasedAction)->bool{
        if id==layer && event.downcast_ref::<DialogAnswer>()==Some(&DialogAnswer::Cancel){return true;}
        if let Some((field,placeholder))=self.field
            && id==field.id(){
            match event.downcast_ref::<TextAction>(){
                Some(TextAction::Changed(text))=>{
                    self.query=text.clone();
                    placeholder.edit(root,|mut w|Placeholder::set_empty(&mut w,text.is_empty()));
                }
                Some(TextAction::Entered(text))=>{self.query=text.clone();self.search();self.rebuild(root,layer);}
                Some(TextAction::Cancelled)=>return true,
                _=>{}
            }
            return false;
        }
        if event.downcast_ref::<Pressed>().is_none(){return false;}
        let Some(action)=self.actions.iter().find(|(widget,_)|*widget==id).map(|(_,a)|*a) else{return false;};
        if matches!(action,Action::Back){return true;}
        if matches!(action,Action::Authorize){
            if self.code.is_some(){crate::system::open_url(VERIFICATION_URL);}
            return false;
        }
        if self.due.is_some(){return false;}
        match action{
            Action::Configure if self.account.is_none()=>{
                use crate::yandex_credentials::{prompt_music_oauth,SaveOutcome};
                match prompt_music_oauth(&t("musicNative.configure"),&t("musicNative.configurationHelp")){
                    Ok(SaveOutcome::Saved)=>self.message="musicNative.configured",
                    Ok(SaveOutcome::Cancelled)=>return false,
                    Err(_)=>self.message="musicNative.failed",
                }
            }
            Action::ConfigureStream if self.account.is_none()=>{
                use crate::yandex_credentials::{prompt_music_stream,SaveOutcome};
                match prompt_music_stream(&t("musicNative.configureStream"),&t("musicNative.streamHelp")){
                    Ok(SaveOutcome::Saved)=>self.message="musicNative.configured",
                    Ok(SaveOutcome::Cancelled)=>return false,
                    Err(_)=>self.message="musicNative.failed",
                }
            }
            Action::Play(index)=>self.play(index),
            Action::Audio(command) if self.current.is_some()=>self.send(Request::Audio(command),self.message),
            Action::Login if self.account.is_none()=>{
                self.reset();
                match Job::start(){
                    Ok(job)=>{self.job=Some(job);self.due=Some(Instant::now()+POLL);self.message="musicNative.gettingCode";}
                    Err(())=>self.message="musicNative.busy",
                }
            }
            Action::Search=>self.search(),
            Action::Logout if self.account.is_some()=>self.send(Request::Logout,"musicNative.waiting"),
            _=>return false,
        }
        self.rebuild(root,layer);false
    }
}
fn error_key(error:Error)->&'static str{
    match error{
        Error::InvalidConfiguration=>"musicNative.configMissing",
        Error::AccessDenied|Error::WrongClient=>"musicNative.denied",
        Error::AccessExpired|Error::LoginExpired=>"musicNative.expired",
        Error::InvalidQuery=>"musicNative.invalid",
        Error::StreamUnavailable=>"musicNative.audioUnavailable",
        _=>"musicNative.failed",
    }
}

#[cfg(test)]
mod tests{
    #[test]
    fn denied_and_expired_have_distinct_messages(){
        use super::*;
        assert_ne!(error_key(Error::AccessDenied),error_key(Error::AccessExpired));
        assert_eq!(error_key(Error::InvalidConfiguration),"musicNative.configMissing");
        // Constructing the catalog is local and never starts a network job.
        let (_,page)=Page::new();assert!(page.job.is_none());assert!(page.deadline().is_none());
    }
}
