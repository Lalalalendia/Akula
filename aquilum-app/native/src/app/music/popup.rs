use super::{MusicPopup,controller::Controller,layout::{self,Action}};
use super::super::{App,Popup};
use crate::ui::{dialog::{self,DialogAnswer},widgets::Pressed};
use masonry::{app::RenderRoot,core::{ErasedAction,WidgetId}};
use std::time::Instant;

impl App {
    pub(in super::super) fn open_music(&mut self,root:&mut RenderRoot) {
        if self.popup.is_some(){return;}
        let controller=Controller::open(Instant::now())
            .with_history_directory(self.workspace.data_dir.clone());
        let (layer,ids)=layout::dialog(&controller.model);
        let id=layer.id();
        super::super::ui_actions::mount_modal(root,layer,id);
        self.popup=Some(Popup::Music(Box::new(MusicPopup{layer:id,ids,controller,closing:false})));
    }

    pub(in super::super) fn on_music_action(&mut self,root:&mut RenderRoot,id:WidgetId,action:&ErasedAction,
        mut popup:Box<MusicPopup>)
    {
        let pressed=action.downcast_ref::<Pressed>().is_some();
        let close=(id==popup.layer && action.downcast_ref::<DialogAnswer>()==Some(&DialogAnswer::Cancel))
            || (id==popup.ids.close && pressed);
        if close {
            if popup.closing || !popup.controller.history_busy() {
                dialog::close(root,popup.layer);
                return;
            }
            // First close stops sampling and waits asynchronously for acknowledged
            // writes. A second explicit close detaches the bounded drain.
            popup.controller.request_close(Instant::now());
            popup.closing=true;popup.refresh(root);
        } else if !popup.closing && pressed
            && let Some((_,command))=popup.ids.actions.iter().find(|(widget,_)|*widget==id)
        {
            match *command {
                Action::OpenOfficial=>{crate::system::open_url("https://music.yandex.ru/");}
                Action::Worker(intent)=>{
                    if popup.controller.action(intent,Instant::now()){popup.refresh(root);}
                }
            }
        }
        self.popup=Some(Popup::Music(popup));
    }

    pub(in super::super) fn poll_music(&mut self,root:&mut RenderRoot,now:Instant) {
        let Some(Popup::Music(popup))=&mut self.popup else{return;};
        let changed=popup.controller.poll(now);
        if popup.closing && !popup.controller.history_busy() {
            if popup.controller.history_failed() {
                popup.closing=false;popup.refresh(root);
            } else {
                dialog::close(root,popup.layer);self.popup=None;
            }
            return;
        }
        if changed{popup.refresh(root);}
    }

    pub(in super::super) fn music_deadline(&self)->Option<Instant> {
        match &self.popup {Some(Popup::Music(popup))=>popup.controller.deadline(),_=>None}
    }
}
