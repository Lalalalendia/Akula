use super::Background;
use masonry::app::RenderRoot;
use std::time::Instant;

impl Background {
    pub(in super::super) fn defer_mini_read(&mut self,root:&RenderRoot,now:Instant){
        if self.mini && self.ids.as_ref().is_some_and(|ids|ids.inner.pointer_busy(root)){
            if let Some(controller)=self.controller.as_mut(){controller.defer_live(now);}
        }
    }

    pub(in super::super) fn patch_mini(&mut self,root:&mut RenderRoot)->bool{
        if !self.mini{return false;}
        match (&mut self.ids,&self.controller){
            (Some(ids),Some(controller))=>ids.inner.patch(root,&controller.model),
            _=>false,
        }
    }
}
