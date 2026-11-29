use super::{Controller,Intent};
use super::super::{history::History,maintenance::{Request,View,can_arm}};
use std::time::Instant;

impl Controller {
    pub(in super::super) fn action(&mut self,intent:Intent,now:Instant)->bool {
        if let Some(changed)=self.browse_action(intent,now){return changed;} if let Intent::Maintenance(request)=intent {
            let allowed=match request {
                Request::Arm=>can_arm(&self.model) && self.schedule.is_none() && !self.history_busy(),
                Request::Confirm(_)=>!self.model.observing && !self.history_busy() && self.schedule.is_none(),
                Request::Cancel(_)=>true,
            };
            let changed=self.maintenance.action(request,allowed,now);
            if changed && matches!(request,Request::Confirm(_)) {
                // Invalidate even on an uncertain error. A detached old read
                // has no receiver; it cannot reintroduce deleted metadata.
                self.reports.close();self.model.report=self.reports.view();self.browser.close();self.model.browser=self.browser.view();
            }
            self.model.maintenance=self.maintenance.view();
            return changed;
        }
        if self.model.maintenance.locked(){return false;}
        self.action_player(intent,now)
    }

    pub(in super::super) fn poll(&mut self,now:Instant)->bool {
        let changed=self.maintenance.poll(now); let browse_changed=self.browser.poll(now);self.model.browser=self.browser.view();
        self.model.maintenance=self.maintenance.view();
        if changed && matches!(self.model.maintenance,View::Done(_)) {
            self.model.observation=Default::default();self.model.observation_used=false;
            // Maintenance is admitted only after the actual recorder stops.
            if let Some(dir)=self.maintenance.directory().cloned() {
                self.history=History::default();self.history.configure(dir);
            }
            self.model.history=self.history.view();
        }
        self.poll_recording(now) || changed || browse_changed
    }
}
