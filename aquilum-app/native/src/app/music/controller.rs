//! Bound native requests; optional observation only while the music dialog is open.
use super::model::{Intent, Model, Notice};
use akula_music_wasapi_lab::external::worker::{ExternalWorker, Operation, Phase};
use std::time::{Duration,Instant};

const POLL:Duration=Duration::from_millis(100);
const TIMEOUT:Duration=Duration::from_secs(15);
const OBSERVE_INTERVAL:Duration=Duration::from_secs(5);

pub(super) struct Controller {
    pub(super) model:Model,
    worker:Option<ExternalWorker>,
    schedule:Option<(Instant,Instant)>,
    started:Option<Instant>,
    next_sample:Option<Instant>,
}
impl Controller {
    pub(super) fn open(now:Instant)->Self {
        match ExternalWorker::start_native() {
            Ok(w)=>Self::with_worker(w,now),
            Err(_)=>Self{model:Model{notice:Notice::Unavailable,..Model::default()},
                worker:None,schedule:None,started:None,next_sample:None},
        }
    }
    pub(super) fn with_worker(worker:ExternalWorker,now:Instant)->Self {
        Self{model:Model::default(),worker:Some(worker),schedule:Some((now,now+TIMEOUT)),
            started:None,next_sample:None}
    }
    pub(super) fn deadline(&self)->Option<Instant> {
        self.schedule.map(|(at,_)|at).or(self.next_sample)
    }

    fn fail(&mut self,notice:Notice) {
        if let Some(w)=self.worker.take(){w.stop();}
        self.model.fail(notice);
        self.schedule=None;
        self.started=None;
        self.next_sample=None;
    }

    fn send(&mut self,op:Operation,now:Instant) {
        self.next_sample=None;
        let result=self.worker.as_mut().map(|w|w.submit(op));
        match result {
            Some(Ok(token))=>{
                self.model.begin(token,op);
                self.started=Some(now);
                self.schedule=Some((now+POLL,now+TIMEOUT));
            }
            _=>self.fail(Notice::Unavailable),
        }
    }

    pub(super) fn action(&mut self,intent:Intent,now:Instant)->bool {
        if let Intent::Confirm(token)=intent {return self.model.confirm(token);}
        if let Intent::Observe(token,enabled)=intent {
            if !self.model.set_observing(token,enabled) {return false;}
            self.next_sample=None;
            if enabled {self.send(Operation::Status{selection:token},now);}
            return true;
        }
        let Some(op)=self.model.operation(intent) else{return false;};
        self.send(op,now);
        true
    }

    fn after_status(&mut self,is_status:bool,started:Option<Instant>,now:Instant) {
        if !self.model.observing {return;}
        let Some(s)=self.model.selected.as_ref().filter(|s|s.approved) else {
            self.model.stop_observing();return;
        };
        if is_status && let Some(started)=started {
            self.model.observation.observe(&s.status,started,now);
        }
        self.next_sample=Some(now+OBSERVE_INTERVAL);
    }

    pub(super) fn poll(&mut self,now:Instant)->bool {
        let Some((due,expires))=self.schedule else {
            if self.next_sample.is_some_and(|due|now>=due) {
                self.next_sample=None;
                if self.model.observing && self.model.idle()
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
