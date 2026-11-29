//! Explicit Windows external-player control preview. No account or PCM history.
#![deny(warnings)]
mod controller;
mod layout;
mod model;
#[cfg(test)] mod tests;

use super::{App,Popup};
use crate::ui::{dialog::{self,DialogAnswer,Modal},widgets::Pressed};
use masonry::{app::RenderRoot,core::{ErasedAction,WidgetId}};
use controller::Controller;
use layout::{Action,Ids};
use std::time::Instant;

pub(super) struct MusicPopup {
    layer:WidgetId,
    ids:Ids,
    controller:Controller,
}
impl MusicPopup {
    fn refresh(&mut self,root:&mut RenderRoot) {
        let (card,ids)=layout::card(&self.controller.model);
        root.edit_widget(self.layer,|mut widget|Modal::set_card(&mut widget.downcast(),card,&layout::title()));
        self.ids=ids;
        root.focus_on(Some(self.layer));
    }
}

impl App {
    pub(super) fn open_music(&mut self,root:&mut RenderRoot) {
        if self.popup.is_some(){return;}
        let controller=Controller::open(Instant::now());
        let (layer,ids)=layout::dialog(&controller.model);
        let id=layer.id();
        super::ui_actions::mount_modal(root,layer,id);
        self.popup=Some(Popup::Music(Box::new(MusicPopup{layer:id,ids,controller})));
    }

    pub(super) fn on_music_action(&mut self,root:&mut RenderRoot,id:WidgetId,action:&ErasedAction,
        mut popup:Box<MusicPopup>)
    {
        let pressed=action.downcast_ref::<Pressed>().is_some();
        if (id==popup.layer && action.downcast_ref::<DialogAnswer>()==Some(&DialogAnswer::Cancel))
            || (id==popup.ids.close && pressed)
        {
            dialog::close(root,popup.layer);
            // Dropping the controller signals stop; no blocking join on the UI.
            return;
        }
        if pressed && let Some((_,command))=popup.ids.actions.iter().find(|(widget,_)|*widget==id) {
            match *command {
                Action::OpenOfficial=>{crate::system::open_url("https://music.yandex.ru/");}
                Action::Worker(intent)=>{
                    if popup.controller.action(intent,Instant::now()){popup.refresh(root);}
                }
            }
        }
        self.popup=Some(Popup::Music(popup));
    }

    pub(super) fn poll_music(&mut self,root:&mut RenderRoot,now:Instant) {
        if let Some(Popup::Music(popup))=&mut self.popup && popup.controller.poll(now) {
            popup.refresh(root);
        }
    }

    pub(super) fn music_deadline(&self)->Option<Instant> {
        match &self.popup {Some(Popup::Music(popup))=>popup.controller.deadline(),_=>None}
    }
}
