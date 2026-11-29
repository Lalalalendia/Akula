use super::{Browser,Phase};
use akula_music_storage::external::report::worker::ReportReader;
use std::{sync::Arc,time::{Duration,Instant}};
const POLL:Duration=Duration::from_millis(100);

impl Browser {
    pub(in super::super) fn poll(&mut self,now:Instant)->bool {
        if self.due.is_none_or(|due|now<due){return false;}
        if let Some(r)=self.retired.as_mut() {
            if matches!(r.join_finished(),Ok(false)){return self.later(now);}
            self.retired=None;
        }
        if self.view.phase==Phase::Closing {
            if let Some(r)=self.reader.as_mut() {
                if matches!(r.join_finished(),Ok(false)){return self.later(now);}
            }
            self.close();return true;
        }
        if let Some(request)=self.pending.take() {
            if self.reader.is_none() {
                let Some(dir)=self.directory.clone() else{return self.failed();};
                match ReportReader::spawn_exclusive_history(dir,"local".into()) {
                    Ok(reader)=>self.reader=Some(reader),
                    Err(_)=>return self.failed(),
                }
            }
            if self.reader.as_mut().is_none_or(|r|r.request(request).is_err()){return self.failed();}
        }
        match self.reader.as_mut().map(ReportReader::poll) {
            Some(Ok(None))=>self.later(now),
            Some(Ok(Some(Ok(page))))=>{
                self.view.page=Some(Arc::new(page));self.view.phase=Phase::Ready;
                self.view.previous=!self.previous.is_empty();self.due=None;true
            }
            Some(Ok(Some(Err(_))))=>{self.view.phase=Phase::Failed;self.due=None;true}
            _=>self.failed(),
        }
    }
    fn later(&mut self,now:Instant)->bool {self.due=Some(now+POLL);false}
    fn failed(&mut self)->bool {
        self.reader=None;self.pending=None;self.view.page=None;
        self.view.phase=Phase::Failed;self.due=None;true
    }
}
