//! Foreground status refresh is independent of the opt-in listening observer.
//! Never send controls, discover another player, or create a history receipt.
use super::{Controller,Intent,Operation};
use std::time::{Duration,Instant};

const INTERVAL:Duration=Duration::from_secs(3);

#[derive(Default)]
pub(super) struct Live {
    foreground:bool,
    pub(super) due:Option<Instant>,
}
impl Live {
    pub(super) fn clear(&mut self){self.due=None;}
}
impl Controller {
    pub(in super::super) fn set_foreground_live(&mut self,enabled:bool,now:Instant) {
        self.live.foreground=enabled;self.sync_live(now);
    }
    fn sync_live(&mut self,now:Instant) {
        let eligible=self.live.foreground && self.model.idle() && self.schedule.is_none()
            && !self.model.observing && !self.history_busy()
            && !self.model.browser.active() && !self.model.maintenance.locked()
            && self.model.selected.as_ref().is_some_and(|s|s.approved);
        if eligible {self.live.due.get_or_insert(now+INTERVAL);}
        else {self.live.clear();}
    }
    pub(in super::super) fn action(&mut self,intent:Intent,now:Instant)->bool {
        let changed=self.action_inner(intent,now);
        self.sync_live(now);changed
    }
    pub(in super::super) fn poll(&mut self,now:Instant)->bool {
        let changed=self.poll_inner(now);
        self.sync_live(now);
        if self.live.due.is_some_and(|due|now>=due) {
            self.live.clear();
            if let Some(selected)=self.model.selected.as_ref().filter(|s|s.approved) {
                self.send(Operation::Status{selection:selected.token},now);
                return true;
            }
        }
        changed
    }
    pub(in super::super) fn deadline(&self)->Option<Instant> {
        [self.schedule.map(|(at,_)|at),self.next_sample,self.live.due,self.history.deadline(),self.reports.deadline(),self.maintenance.deadline(),self.browser.deadline()].into_iter().flatten().min()
    }

}
