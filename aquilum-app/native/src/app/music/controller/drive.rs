//! One event-loop driver for native status, recovery and local history.
use super::{Controller,Intent,Operation,Worker};
use std::time::Instant;

impl Controller {
    pub(in super::super) fn action(&mut self,intent:Intent,now:Instant)->bool {
        let changed=if let Intent::Show(section)=intent {return self.show_section(section,now);}else if intent==Intent::Reconnect {self.reconnect_with(now,Worker::start)}
            else {self.action_inner(intent,now)};
        self.sync_live(now);self.sync_recovery(now);changed
    }
    pub(in super::super) fn poll(&mut self,now:Instant)->bool {
        self.poll_with(now,Worker::start)
    }
    pub(in super::super) fn poll_with(&mut self,now:Instant,start:impl FnOnce()->Result<Worker,()>)->bool {
        let changed=self.poll_inner(now);
        self.sync_live(now);self.sync_recovery(now);
        if self.poll_recovery(now,start){return true;}
        if self.live.due.is_some_and(|due|now>=due) {
            self.live.clear();
            if let Some(selected)=self.model.selected.as_ref().filter(|s|s.approved) {
                self.send(Operation::Status{selection:selected.token},now);
                self.sync_recovery(now);return true;
            }
        }
        changed
    }
    pub(in super::super) fn deadline(&self)->Option<Instant> {
        [self.schedule.map(|(at,_)|at),self.next_sample,self.live.due,self.recovery.due,
            self.history.deadline(),self.reports.deadline(),self.maintenance.deadline(),self.browser.deadline()]
            .into_iter().flatten().min()
    }
}
