//! Direct provider catalog. Browser is used only for device authorization.
use crate::{i18n::t,ui::{dialog::Modal,editor::TextEditor,
    handle::Handle,search::Placeholder}};
use aquilum_core::music_catalog::{SearchResults,yandex::{Account,Error}};
use masonry::{app::RenderRoot,core::{NewWidget,WidgetId},widgets::Flex};
use std::time::{Duration,Instant};
mod worker; mod card; mod results; mod player; mod events; mod buttons; mod entry; mod queue;
use akula_music::direct_ipc::{Command,Status};
use worker::{Job,Reply,Request,Start}; use queue::{Queue,Pending};

const POLL:Duration=Duration::from_millis(100);
#[derive(Clone,Copy)]
enum Action {Configure,ConfigureStream,Login,Authorize,Search,Play(usize),Audio(Command),Skip(i64),Next,Previous,Logout,Forget,Back}

pub(in super::super) struct Page{
    job:Option<Job>, due:Option<Instant>, account:Option<Account>, code:Option<String>, remembered:bool,
    result:Option<SearchResults>, query:String, message:&'static str,
    current:Option<String>, current_duration_ms:u64, playback:Option<Status>, next_status:Option<Instant>, queued_audio:Option<Pending>, queue:Option<Queue>, stop_requested:bool,
    position:Option<Handle<crate::ui::widgets::Label>>,
    actions:Vec<(WidgetId,Action)>, field:Option<(Handle<TextEditor>,Handle<Placeholder>)>,
}

impl Page{
    fn empty()->Self{
        Self{job:None,due:None,account:None,code:None,remembered:false,result:None,
            query:String::new(),message:"musicNative.explanation",actions:Vec::new(),field:None,
            current:None,current_duration_ms:0,playback:None,next_status:None,queued_audio:None,queue:None,stop_requested:false,position:None}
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
            Reply::Login(Ok(Some((account,remembered))))=>{self.account=Some(account);self.remembered=remembered;self.code=None;self.message="musicNative.connected";}
            Reply::Login(Ok(None))=>{self.reset();self.message="musicNative.explanation";}
            Reply::Login(Err(e))=>{self.reset();self.message=error_key(e);}
            Reply::Search(Ok(result))=>{self.result=Some(result);self.message="musicNative.connected";}
            Reply::Search(Err(e))=>{
                self.result=None;self.message=error_key(e);
                if matches!(e,Error::AccessExpired|Error::AccessDenied|Error::WrongClient|Error::CredentialStore){self.reset();}
            }
            Reply::Playback(result)=>{if !self.complete_playback(root,result,now){return;}}
            Reply::Logout(result)=>{self.reset();self.message=match result{Ok(())=>"musicNative.signedOut",Err(Error::CredentialStore)=>"musicNative.forgetFailed",Err(_)=>"musicNative.logoutFailed"};}
            Reply::Forgot(result)=>{self.reset();self.message=if result.is_ok(){"musicNative.forgot"}else{"musicNative.forgetFailed"};}
            Reply::Discarded=>{self.message="musicNative.stopped";}
            Reply::Disconnected=>{self.reset();self.message="musicNative.failed";}
        }
        self.rebuild(root,layer);
    }
    fn reset(&mut self){self.job=None;self.account=None;self.code=None;self.remembered=false;self.result=None;self.due=None;self.clear_playback();}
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

}
fn error_key(error:Error)->&'static str{
    match error{
        Error::InvalidConfiguration=>"musicNative.configMissing",
        Error::AccessDenied|Error::WrongClient=>"musicNative.denied",
        Error::AccessExpired|Error::LoginExpired=>"musicNative.expired",
        Error::InvalidQuery=>"musicNative.invalid",
        Error::StreamUnavailable=>"musicNative.audioUnavailable",
        Error::CredentialStore=>"musicNative.storeFailed",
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
        let page=Page::empty();assert!(page.job.is_none());assert!(page.deadline().is_none());
    }
}
