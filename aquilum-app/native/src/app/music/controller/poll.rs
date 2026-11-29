use super::{Controller, Notice, Operation, POLL};
use akula_music_wasapi_lab::external::worker::Phase;
use std::time::{Duration,Instant};

impl Controller {
    pub(super) fn poll_native(&mut self,now:Instant)->bool {
        let Some((due,expires))=self.schedule else {
            if self.next_sample.is_some_and(|due|now>=due) {
                self.next_sample=None;
                if self.model.observing && self.model.idle() && self.history.can_sample()
                    && let Some(s)=self.model.selected.as_ref().filter(|s|s.approved)
                {
                    self.send(Operation::Status{selection:s.token},now);
                    return true;
                }
                self.model.stop_observing();
            }
            return false;
        };
        if now<due{return false;}
        if now>=expires {self.fail(Notice::TimedOut);return true;}
        let Some(w)=self.worker.as_mut() else {self.fail(Notice::Unavailable);return true;};
        match w.phase() {
            Phase::Opening=>{},
            Phase::Ready if !self.model.ready=>{
                self.model.ready=true;self.model.notice=Notice::Ready;
                self.send(Operation::List,now);return true;
            }
            Phase::Ready=>match w.poll() {
                Ok(Some(reply))=>{
                    self.schedule=None;
                    let started=self.started.take();
                    let is_status=matches!(self.model.pending,Some((_,Operation::Status{..})));
                    match self.model.receive(reply) {
                        Ok(Some(op))=>self.send(op,now),
                        Ok(None)=>self.after_status(is_status,started,now),
                        Err(())=>self.fail(Notice::Unavailable),
                    }
                    return true;
                }
                Ok(None)=>{},
                Err(_)=>{self.fail(Notice::Unavailable);return true;}
            },
            _=>{self.fail(Notice::Unavailable);return true;}
        }
        self.schedule=Some(((now+POLL).min(expires),expires));
        false
    }
}
