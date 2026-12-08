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
        if matches!(action,Action::Back){return true;}
        if matches!(action,Action::Authorize){
            if self.code.is_some(){crate::system::open_url(VERIFICATION_URL);}
            return false;
        }
        match action{
            Action::Audio(command)=>{self.audio(command);return false;}
            Action::Skip(delta)=>{self.skip(delta);return false;}
            Action::Next|Action::Previous=>{if self.navigate(matches!(action,Action::Previous)){self.rebuild(root,layer);}return false;}
            Action::RepeatMode|Action::ShuffleMode=>{if self.change_mode(matches!(action,Action::RepeatMode)){self.rebuild(root,layer);}return false;}
            _=>{}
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
            Action::Login if self.account.is_none()=>self.start(Start::Login),
            Action::Forget if self.account.is_none()=>self.start(Start::Forget),
            Action::Search=>self.search(),
            Action::Logout if self.account.is_some()=>self.send(Request::Logout,"musicNative.waiting"),
            _=>return false,
        }
        self.rebuild(root,layer);false
    }
}
