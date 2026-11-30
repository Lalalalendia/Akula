use super::{MusicPopup,RenderRoot,WidgetId,ErasedAction,Instant};
use super::super::model::Intent;
use akula_music::external::Control;
use crate::ui::widgets::SeekTo;

impl MusicPopup {
    pub(super) fn seek(&mut self,root:&mut RenderRoot,id:WidgetId,action:&ErasedAction)->bool {
        let Some((widget,selection))=self.ids.seek else{return false;};
        if widget!=id{return false;}
        if !self.closing && let Some(SeekTo(ms))=action.downcast_ref::<SeekTo>()
            && self.controller.action(Intent::Control(selection,Control::SeekMs(*ms)),Instant::now()) {
            self.refresh(root);
        }
        true
    }
}
