//! One explicit recovery attempt after terminal helper failure. Never replay a
//! command, select a player, or restart recording. The native admission lease
//! still prevents a replacement from overlapping old process cleanup.
use super::{Controller,Notice,Worker,TIMEOUT};
use std::time::Instant;

impl Controller {
    pub(in super::super) fn reconnect_with(
        &mut self,now:Instant,start:impl FnOnce()->Result<Worker,()>,
    )->bool {
        if !self.model.can_reconnect() || self.worker.is_some()
            || self.schedule.is_some() || self.started.is_some() || self.history_busy() {
            return false;
        }
        // Keep the existing history/report owners and their committed views.
        self.model.fail(Notice::Opening);
        match start() {
            Ok(worker)=>{
                self.worker=Some(worker);
                self.schedule=Some((now,now+TIMEOUT));
            }
            Err(())=>self.model.notice=Notice::Unavailable,
        }
        true
    }
}
