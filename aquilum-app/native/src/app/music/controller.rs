//! Bound native requests; optional observation only while the music dialog is open.
use super::model::{Intent, Model, Notice};
use akula_music_wasapi_lab::external::worker::{ExternalWorker, Operation};
use std::time::{Duration,Instant};
mod poll;

const POLL:Duration=Duration::from_millis(100);
const TIMEOUT:Duration=Duration::from_secs(15);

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
}
