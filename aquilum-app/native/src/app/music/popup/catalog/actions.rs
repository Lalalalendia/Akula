use super::{MusicPopup,RenderRoot,WidgetId,ErasedAction,View};
impl MusicPopup{
    pub(in super::super) fn catalog_action(&mut self,root:&mut RenderRoot,id:WidgetId,action:&ErasedAction)->bool {
        let Some(view)=self.catalog.as_mut() else{return false;};
        if view.action(root,self.layer,id,action) {
            let native=matches!(view,View::Native(_));self.catalog=None;
            if native{self.controller.set_foreground_live(true,std::time::Instant::now());}
            self.refresh(root);
        }
        true
    }
}
