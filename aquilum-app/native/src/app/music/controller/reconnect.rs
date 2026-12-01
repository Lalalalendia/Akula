//! Bounded foreground recovery. A new helper can enumerate sessions, but an
//! app label is not a stable session identity across a process restart.
//! Never replay controls, auto-confirm a new selection, or restart recording.
use super::{Controller,Notice,Operation,Worker,TIMEOUT};
use std::time::{Duration,Instant};

const DELAYS:[Duration;3]=[Duration::from_secs(1),Duration::from_secs(3),Duration::from_secs(10)];

#[derive(Default)]
pub(super) struct Recovery {
    attempts:usize,
    pub(super) due:Option<Instant>,
}

impl Controller {
    fn can_restart(&self)->bool {
        self.model.can_reconnect() && self.worker.is_none()
            && self.schedule.is_none() && self.started.is_none() && !self.history_busy()
    }
    fn can_relist(&self)->bool {
        let lost=self.model.notice==Notice::RequestFailed && self.model.listing.is_none();
        let still_empty=self.recovery.attempts>0 && self.model.listing.as_ref()
            .is_some_and(|(_,names)|names.is_empty());
        self.worker.is_some() && self.model.idle() && (lost || still_empty)
            && self.model.selected.is_none()
            && !self.model.observing && !self.model.history.busy() && !self.history_busy()
            && !self.model.maintenance.locked() && !self.model.browser.active()
            && self.schedule.is_none() && self.started.is_none()
    }
    fn try_reconnect(&mut self,now:Instant,start:impl FnOnce()->Result<Worker,()>)->bool {
        if !self.can_restart(){return false;}
        // Preserve the history and report owners, and let the existing
        // process admission lease fence any previous helper still closing.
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
    pub(in super::super) fn reconnect_with(
        &mut self,now:Instant,start:impl FnOnce()->Result<Worker,()>,
    )->bool {
        if !self.can_restart(){return false;}
        self.recovery=Recovery::default();
        let changed=self.try_reconnect(now,start);
        self.sync_recovery(now);changed
    }
    pub(super) fn sync_recovery(&mut self,now:Instant) {
        let listed=self.model.ready && self.model.listing.as_ref()
            .is_some_and(|(_,names)|!names.is_empty() || self.recovery.attempts==0);
        if !self.live.foreground || listed {
            self.recovery=Recovery::default();return;
        }
        if self.can_restart() || self.can_relist() {
            if let Some(delay)=DELAYS.get(self.recovery.attempts) {
                self.recovery.due.get_or_insert(now+*delay);
                return;
            }
        }
        self.recovery.due=None;
    }
    pub(super) fn poll_recovery(
        &mut self,now:Instant,start:impl FnOnce()->Result<Worker,()>,
    )->bool {
        if self.recovery.due.is_none_or(|due|now<due){return false;}
        self.recovery.due=None;
        if !self.live.foreground || self.recovery.attempts>=DELAYS.len()
            || !(self.can_restart() || self.can_relist()){return false;}
        self.recovery.attempts+=1;
        if self.can_restart(){self.try_reconnect(now,start);}
        else {self.send(Operation::List,now);}
        self.sync_recovery(now);true
    }
}
