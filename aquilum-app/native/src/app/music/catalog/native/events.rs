use super::{Page,Action,Request,Start};
use crate::{i18n::t,ui::{dialog::DialogAnswer,editor::TextAction,search::Placeholder,widgets::Pressed}};
use aquilum_core::music_catalog::yandex::VERIFICATION_URL;
use masonry::{app::RenderRoot,core::{ErasedAction,WidgetId}};

impl Page{
    pub(in super::super::super) fn action(&mut self,root:&mut RenderRoot,layer:WidgetId,id:WidgetId,event:&ErasedAction)->bool{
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
        if let Some(close)=self.immediate_action(root,layer,action){return close;}
        if self.due.is_some(){return false;}
        if self.delayed_action(action){self.rebuild(root,layer);}
        false
    }

    fn delayed_action(&mut self,action:Action)->bool{
        match action{
            Action::Configure|Action::ConfigureStream if self.account.is_none()=>{
                if !self.configure_action(action){return false;}
            }
            Action::Play(index)=>self.play(index),
            Action::Login if self.account.is_none()=>self.start(Start::Login),
            Action::Forget if self.account.is_none()=>self.start(Start::Forget),
            Action::Search=>self.search(),
            Action::Logout if self.account.is_some()=>self.send(Request::Logout,"musicNative.waiting"),
            _=>return false,
        }
        true
    }

    fn configure_action(&mut self,action:Action)->bool{
        match action{
            Action::Configure=>{
                use crate::yandex_credentials::{prompt_music_oauth,SaveOutcome};
                match prompt_music_oauth(&t("musicNative.configure"),&t("musicNative.configurationHelp")){
                    Ok(SaveOutcome::Saved)=>self.message="musicNative.configured",
                    Ok(SaveOutcome::Cancelled)=>return false,
                    Err(_)=>self.message="musicNative.failed",
                }
            }
            Action::ConfigureStream=>{
                use crate::yandex_credentials::{prompt_music_stream,SaveOutcome};
                match prompt_music_stream(&t("musicNative.configureStream"),&t("musicNative.streamHelp")){
                    Ok(SaveOutcome::Saved)=>self.message="musicNative.configured",
                    Ok(SaveOutcome::Cancelled)=>return false,
                    Err(_)=>self.message="musicNative.failed",
                }
            }
            _=>return false,
        }
        true
    }

    fn immediate_action(&mut self,root:&mut RenderRoot,layer:WidgetId,action:Action)->Option<bool>{
        if matches!(action,Action::Back){return Some(true);}
        if matches!(action,Action::Authorize){
            if self.code.is_some(){crate::system::open_url(VERIFICATION_URL);}
            return Some(false);
        }
        match action{
            Action::Audio(command)=>{self.audio(command);return Some(false);}
            Action::Skip(delta)=>{self.skip(delta);return Some(false);}
            Action::Next|Action::Previous=>{if self.navigate(matches!(action,Action::Previous)){self.rebuild(root,layer);}return Some(false);}
            _=>{}
        }
        None
    }
}
