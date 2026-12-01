use super::{Controller,Notice};
use super::super::history::Phase;
use std::{path::PathBuf,time::{Duration,Instant}};

const SAMPLE_INTERVAL:Duration=Duration::from_secs(5);
impl Controller {
    pub(in super::super) fn with_history_directory(mut self,dir:PathBuf)->Self {
        self.history.configure(dir.clone());self.model.history=self.history.view();
        self.reports.configure(dir.clone());self.model.report=self.reports.view();self.maintenance.configure(dir.clone());self.model.maintenance=self.maintenance.view();self.browser.configure(dir);self.model.browser=self.browser.view();self
    }
    pub(in super::super) fn history_busy(&self)->bool {self.history.busy()}
    pub(in super::super) fn history_failed(&self)->bool {self.history.view().phase==Phase::Failed}
    pub(in super::super) fn request_close(&mut self,now:Instant) {
        self.set_foreground_live(false,now);self.fail(Notice::Ready);
        self.history.stop(now);self.model.history=self.history.view();
        self.reports.close();self.model.report=self.reports.view();self.browser.close();self.model.browser=self.browser.view();
    }

    pub(super) fn poll_recording(&mut self,now:Instant)->bool {
        let report_changed=self.reports.poll(now);
        let before=self.model.history;
        let could_sample=self.history.can_sample();
        self.history.poll(now);
        let phase=self.history.view().phase;
        if phase==Phase::Draining ||
            (matches!(phase,Phase::Saved|Phase::Failed) && before.busy()) {
            self.model.stop_observing();self.next_sample=None;
        } else if self.model.observing && !could_sample && self.history.can_sample()
            && self.schedule.is_none() {
            self.next_sample=Some(if before.phase==Phase::Opening{now}else{now+SAMPLE_INTERVAL});
        }
        let changed=self.poll_native(now);
        if !self.model.observing {self.history.stop(now);}
        self.model.history=self.history.view();
        self.model.report=self.reports.view();
        changed || report_changed || before!=self.model.history
    }

    pub(super) fn after_status(&mut self,is_status:bool,started:Option<Instant>,now:Instant) {
        if !self.model.observing || !self.history.can_sample(){return;}
        let Some(s)=self.model.selected.as_ref().filter(|s|s.approved) else {
            self.model.stop_observing();return;
        };
        if is_status && let Some(started)=started {
            let ms=self.model.observation.observe_delta_ms(&s.status,started,now);
            self.history.capture(&s.status,ms,now);
        }
        if self.history.can_sample(){self.next_sample=Some(now+SAMPLE_INTERVAL);}
    }
}
