use super::{Attached, Manager, Notice};
use std::sync::Arc;

impl Manager<'_> {
    pub(super) fn caption_page(&mut self, track: Arc<Attached>, page: i64) {
        if self
            .shared
            .playback
            .selected()
            .is_some_and(|active| Arc::ptr_eq(&active, &track))
        {
            self.caption_update(track.load(&self.queue, page));
        }
    }

    pub(super) fn refresh_captions(&mut self) {
        if let Some(track) = self.shared.playback.selected() {
            self.caption_update(track.update_if_advanced(&self.queue));
        }
    }

    pub(super) fn caption_update(&mut self, result: Result<bool, String>) {
        match result {
            Ok(true) => self.shared.playback.notify(self.wake),
            Ok(false) => (),
            Err(error) => {
                self.shared.playback.select(None, self.wake);
                self.view.notice = Some(Notice::Error(error));
            }
        }
    }
}
