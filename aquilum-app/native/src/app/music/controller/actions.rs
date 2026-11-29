use super::{Controller,Intent,Operation};
use std::time::Instant;

impl Controller {
    pub(in super::super) fn action(&mut self,intent:Intent,now:Instant)->bool {
        if let Intent::Report(request)=intent {
            let changed=self.reports.action(request,now);
            self.model.report=self.reports.view();return changed;
        }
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
}
