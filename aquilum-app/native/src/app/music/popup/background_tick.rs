use super::{App,RenderRoot,Instant};

impl App {
    pub(super) fn poll_music_background(&mut self,root:&mut RenderRoot,now:Instant) {
        self.music_background.defer_mini_read(root,now);let before=self.music_background.state();
        if self.music_background.poll(now) {
            if self.music_background.state()!=before {self.sync_music_rail(root);}
            if self.music_background.has_mini() && !self.music_background.patch_mini(root){self.sync_music_mini(root);}
        }
    }
}
