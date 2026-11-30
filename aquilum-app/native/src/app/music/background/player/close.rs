use super::{Background,Instant};

impl Background {
    /// Hiding the mini-player never starts a recorder. A previously consented
    /// recorder (or accepted writes in its drain) stays owned by the rail.
    pub(in super::super::super) fn dismiss_mini(&mut self,now:Instant) {
        if !self.mini{return;}
        if let Some(c)=self.controller.as_mut().filter(|c|c.history_busy()) {
            self.mini=false;self.ids=None;
            c.set_foreground_live(false,now);
        }else{self.shutdown(now);}
    }
}
