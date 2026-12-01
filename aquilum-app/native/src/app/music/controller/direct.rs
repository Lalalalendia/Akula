use super::{Controller,Notice};
use std::time::Instant;
impl Controller{
    /// Leave the old controller's external player alone, but retire its
    /// helper before direct playback acquires the same process-wide lease.
    pub(in super::super) fn enter_direct(&mut self)->bool{
        if self.model.observing||self.history_busy(){return false;}
        self.set_foreground_live(false,Instant::now());
        self.fail(Notice::Unavailable);
        true
    }
}
