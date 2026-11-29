use super::{Browser,ExportState,Phase};
use akula_music_storage::external::report::worker::{HistoryReply,HistoryTask,ReportReader};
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
        if self.view.export.busy() {return self.poll_export(now);}
        if let Some(request)=self.pending.take() {
            if self.reader.is_none() {
                let Some(dir)=self.directory.clone() else{return self.failed();};
                match ReportReader::spawn_exclusive_browser(dir,"local".into()) {
                    Ok(reader)=>self.reader=Some(reader),
                    Err(_)=>return self.failed(),
                }
            }
            if self.reader.as_mut().is_none_or(|r|r.request(HistoryTask::Page(request)).is_err()){return self.failed();}
        }
        match self.reader.as_mut().map(ReportReader::poll) {
            Some(Ok(None))=>self.later(now),
            Some(Ok(Some(Ok(HistoryReply::Page(page)))))=>{
                self.view.page=Some(Arc::new(page));self.view.phase=Phase::Ready;
                self.view.previous=!self.previous.is_empty();self.due=None;true
            }
            Some(Ok(Some(Err(_))))=>{self.view.phase=Phase::Failed;self.due=None;true}
            _=>self.failed(),
        }
    }
    pub(super) fn later(&mut self,now:Instant)->bool {self.due=Some(now+POLL);false}
    fn failed(&mut self)->bool {
        self.reader=None;self.pending=None;self.view.page=None;
        self.view.phase=Phase::Failed;self.due=None;true
    }
}

impl Browser {
    fn poll_export(&mut self,now:Instant)->bool {
        let reply=self.reader.as_mut().map(ReportReader::poll);
        if matches!(reply,Some(Ok(None))){return self.later(now);}
        let canceled=self.export_cancel.take().is_some_and(|c|c.canceled());
        self.view.export=match reply {
            Some(Ok(Some(Ok(HistoryReply::Export(result)))))=>ExportState::Done(result.rows),
            _ if canceled=>ExportState::Canceled,
            _=>ExportState::Failed,
        };
        self.due=None;true
    }
}
