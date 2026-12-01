use super::{App,Popup,dialog,RenderRoot,Instant}; use super::super::layout::quiet;

impl App {
    pub(in super::super::super) fn poll_music(&mut self,root:&mut RenderRoot,now:Instant) {
        self.poll_music_background(root,now);
        let Some(Popup::Music(popup))=&mut self.popup else{return;};
        if popup.catalog.is_none() && popup.ids.pointer_busy(root){popup.controller.defer_live(now);} let before=quiet::snapshot(&popup.controller.model);let changed=popup.controller.poll(now);if let Some(view)=popup.catalog.as_mut(){view.poll(root,popup.layer,now);}
        if popup.closing && !popup.controller.history_busy() {
            if popup.controller.history_failed() {
                popup.closing=false;popup.refresh(root);
            } else {
                dialog::close(root,popup.layer);self.popup=None;
            }
            return;
        }
        if changed && (before.is_none() || before!=quiet::snapshot(&popup.controller.model)) && (popup.catalog.is_some() || !popup.ids.patch(root,&popup.controller.model)){popup.refresh(root);}
    }

    pub(in super::super::super) fn music_deadline(&self)->Option<Instant> {
        let popup=match &self.popup {Some(Popup::Music(popup))=>[popup.controller.deadline(),popup.catalog.as_ref().and_then(|v|v.deadline())].into_iter().flatten().min(),_=>None};
        [popup,self.music_background.deadline()].into_iter().flatten().min()
    }

    pub(in super::super::super) fn shutdown_music(&mut self) {
        let now=Instant::now();
        if let Some(Popup::Music(popup))=&mut self.popup {
            popup.catalog=None;popup.controller.request_close(now);
            popup.controller.poll(now);
        }
        self.music_background.shutdown(now);
    }
}
