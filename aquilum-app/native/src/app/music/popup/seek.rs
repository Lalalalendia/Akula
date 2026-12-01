use super::{MusicPopup,RenderRoot,WidgetId,ErasedAction,Instant};

impl MusicPopup {
    pub(super) fn seek(&mut self,root:&mut RenderRoot,id:WidgetId,action:&ErasedAction)->bool {
        let Some(intent)=self.ids.slider_intent(id,action) else{return false;};
        if !self.closing && self.controller.action(intent,Instant::now()) {
            self.refresh(root);
        }
        true
    }
}
