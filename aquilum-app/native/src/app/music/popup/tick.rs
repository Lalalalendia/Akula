use super::{App,Popup,dialog,RenderRoot,Instant};

impl App {
    pub(in super::super::super) fn poll_music(&mut self,root:&mut RenderRoot,now:Instant) {
        if self.music_background.poll(now){if self.music_background.has_mini(){self.sync_music_mini(root);}else{self.sync_music_rail(root);}}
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

    pub(in super::super::super) fn music_deadline(&self)->Option<Instant> {
        let popup=match &self.popup {Some(Popup::Music(popup))=>popup.controller.deadline(),_=>None};
        [popup,self.music_background.deadline()].into_iter().flatten().min()
    }

    pub(in super::super::super) fn shutdown_music(&mut self) {
        let now=Instant::now();
        if let Some(Popup::Music(popup))=&mut self.popup {
            popup.controller.request_close(now);
            popup.controller.poll(now);
        }
        self.music_background.shutdown(now);
    }
}
