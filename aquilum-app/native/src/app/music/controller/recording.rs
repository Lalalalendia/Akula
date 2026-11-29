use super::{Controller,Intent,Notice,Operation};
use super::super::history::Phase;
use std::{path::PathBuf,time::{Duration,Instant}};

const SAMPLE_INTERVAL:Duration=Duration::from_secs(5);
impl Controller {
    pub(in super::super) fn with_history_directory(mut self,dir:PathBuf)->Self {
        self.history.configure(dir);self.model.history=self.history.view();self
    }
    pub(in super::super) fn history_busy(&self)->bool {self.history.busy()}
    pub(in super::super) fn history_failed(&self)->bool {self.history.view().phase==Phase::Failed}
    pub(in super::super) fn request_close(&mut self,now:Instant) {
        self.fail(Notice::Ready);
        self.history.stop(now);self.model.history=self.history.view();
    }

    pub(in super::super) fn action(&mut self,intent:Intent,now:Instant)->bool {
        if let Intent::Confirm(token)=intent {return self.model.confirm(token);}
        if let Intent::Persist(token)=intent {
            if !self.history.view().can_start() || self.history.busy() || self.model.observing
                || !self.model.set_observing(token,true){return false;}
            self.next_sample=None;
            if !self.history.start(now){self.model.stop_observing();}
            self.model.history=self.history.view();
            return true;
        }
        if let Intent::Observe(token,enabled)=intent {
            if enabled && self.history.busy(){return false;}
            if !self.model.set_observing(token,enabled){return false;}
            self.next_sample=None;
            if enabled {self.send(Operation::Status{selection:token},now);}
            else {self.history.stop(now);}
            self.model.history=self.history.view();
            return true;
        }
        let Some(op)=self.model.operation(intent) else{return false;};
        self.send(op,now);
        if !self.model.observing {self.history.stop(now);}
        self.model.history=self.history.view();
        true
    }

    pub(in super::super) fn poll(&mut self,now:Instant)->bool {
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
        changed || before!=self.model.history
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
