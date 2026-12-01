//! Foreground status refresh is independent of the opt-in listening observer.
//! Never send controls, discover another player, or create a history receipt.
use super::{Controller,super::model::Section}; mod navigation; mod defer;
use std::time::{Duration,Instant};

const INTERVAL:Duration=Duration::from_secs(3);

#[derive(Default)]
pub(super) struct Live {
    pub(super) foreground:bool,
    pub(super) due:Option<Instant>,
}
impl Live {
    pub(super) fn clear(&mut self){self.due=None;}
}
impl Controller {
    pub(in super::super) fn set_foreground_live(&mut self,enabled:bool,now:Instant) {
        self.live.foreground=enabled;self.sync_live(now);self.sync_recovery(now);
    }
    pub(super) fn sync_live(&mut self,now:Instant) {
        let eligible=self.live.foreground && self.model.section!=Section::History && self.model.idle() && self.schedule.is_none()
            && !self.model.observing && !self.history_busy()
            && !self.model.browser.active() && !self.model.maintenance.locked()
            && self.model.selected.as_ref().is_some_and(|s|s.approved);
        if eligible {self.live.due.get_or_insert(now+INTERVAL);}
        else {self.live.clear();}
    }
}
