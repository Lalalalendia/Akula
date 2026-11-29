//! Poll only while opening or while one native operation is pending.
use super::model::{Intent, Model, Notice};
use akula_music_wasapi_lab::external::worker::{ExternalWorker, Operation, Phase};
use std::time::{Duration,Instant};

const POLL:Duration=Duration::from_millis(100);
const TIMEOUT:Duration=Duration::from_secs(15);

pub(super) struct Controller {
    pub(super) model:Model,
    worker:Option<ExternalWorker>,
    schedule:Option<(Instant,Instant)>,
}
impl Controller {
    pub(super) fn open(now:Instant)->Self {
        match ExternalWorker::start_native() {
            Ok(w)=>Self::with_worker(w,now),
            Err(_)=>Self{model:Model{notice:Notice::Unavailable,..Model::default()},worker:None,schedule:None},
        }
    }
    pub(super) fn with_worker(worker:ExternalWorker,now:Instant)->Self {
        Self{model:Model::default(),worker:Some(worker),schedule:Some((now,now+TIMEOUT))}
    }
    pub(super) fn deadline(&self)->Option<Instant> {self.schedule.map(|(at,_)|at)}

    fn fail(&mut self,notice:Notice) {
        if let Some(w)=self.worker.take(){w.stop();}
        self.model.fail(notice);
        self.schedule=None;
    }

    fn send(&mut self,op:Operation,now:Instant) {
        let result=self.worker.as_mut().map(|w|w.submit(op));
        match result {
            Some(Ok(token))=>{
                self.model.begin(token,op);
                self.schedule=Some((now+POLL,now+TIMEOUT));
            }
            _=>self.fail(Notice::Unavailable),
        }
    }

    pub(super) fn action(&mut self,intent:Intent,now:Instant)->bool {
        if let Intent::Confirm(token)=intent {return self.model.confirm(token);}
        let Some(op)=self.model.operation(intent) else{return false;};
        self.send(op,now);
        true
    }

    pub(super) fn poll(&mut self,now:Instant)->bool {
        let Some((due,expires))=self.schedule else{return false;};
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
                    match self.model.receive(reply) {
                        Ok(Some(op))=>self.send(op,now),
                        Ok(None)=>{},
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
