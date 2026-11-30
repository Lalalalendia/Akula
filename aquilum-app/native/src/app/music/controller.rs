//! Bound native requests; optional observation with explicit foreground/background admission.
use super::model::{Intent, Model, Notice};
use akula_music_wasapi_lab::external::worker::{ExternalWorker, Operation};
use std::time::{Duration,Instant};
mod poll; mod recording; mod actions; mod maintenance; mod browse; mod export; mod delete; mod worker; use worker::Worker;
use super::{history::History,reports::Reports,maintenance::Maintenance,browse::Browser};

const POLL:Duration=Duration::from_millis(100);
const TIMEOUT:Duration=Duration::from_secs(15);

pub(super) struct Controller {
    pub(super) model:Model,
    worker:Option<Worker>,
    schedule:Option<(Instant,Instant)>,
    started:Option<Instant>,
    next_sample:Option<Instant>, history:History, reports:Reports, maintenance:Maintenance, browser:Browser,
}
impl Controller {
    pub(super) fn open(now:Instant)->Self {
        match ExternalWorker::start_native() {
            Ok(w)=>Self::with_worker(w,now),
            Err(_)=>Self{model:Model{notice:Notice::Unavailable,..Model::default()},
                worker:None,schedule:None,started:None,next_sample:None,history:History::default(),reports:Reports::default(),maintenance:Maintenance::default(),browser:Browser::default()},
        }
    }
    pub(super) fn with_worker(worker:impl Into<Worker>,now:Instant)->Self {
        Self{model:Model::default(),worker:Some(worker.into()),schedule:Some((now,now+TIMEOUT)),
            started:None,next_sample:None,history:History::default(),reports:Reports::default(),maintenance:Maintenance::default(),browser:Browser::default()}
    }
    pub(super) fn deadline(&self)->Option<Instant> {
        [self.schedule.map(|(at,_)|at),self.next_sample,self.history.deadline(),self.reports.deadline(),self.maintenance.deadline(),self.browser.deadline()].into_iter().flatten().min()
    }

    fn fail(&mut self,notice:Notice) {
        if let Some(mut w)=self.worker.take(){w.stop();}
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
}
