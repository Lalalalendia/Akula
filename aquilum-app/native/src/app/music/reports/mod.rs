//! Explicit refresh of committed estimates; independent of media selection.
pub(super) mod calendar;
use akula_music_storage::external::report::{dashboard::Dashboard,worker::ReportReader};
use chrono::Local;
use std::{path::PathBuf,sync::Arc,time::{Duration,Instant}};

const POLL:Duration=Duration::from_millis(100);
mod view; mod release; pub(super) use view::{Category,Period,Phase,Request,View};
#[derive(Default)]
pub(super) struct Reports {
    directory:Option<PathBuf>,
    reader:Option<ReportReader<Dashboard>>,
    view:View,
    due:Option<Instant>,
}
impl Reports {
    pub(super) fn configure(&mut self,dir:PathBuf) {
        self.directory=Some(dir);self.view.phase=Phase::Idle;
    }
    pub(super) fn view(&self)->View {self.view.clone()}
    pub(super) fn deadline(&self)->Option<Instant> {self.due}
    pub(super) fn action(&mut self,request:Request,now:Instant)->bool {
        match request {
            Request::Select(period) if self.view.report.is_some() && self.view.period!=period=>{
                self.view.period=period;true
            }
            Request::Rank(category) if self.view.report.is_some() && self.view.category!=category=>{
                self.view.category=category;true
            }
            Request::Select(_)|Request::Rank(_)=>false,
            Request::Refresh=>self.refresh(now),
        }
    }
    fn refresh(&mut self,now:Instant)->bool {
        let Some(dir)=self.directory.clone() else{return false;};
        if self.view.phase==Phase::Loading{return false;}
        self.view.report=None;
        let local=Local::now();
        self.view.offset_seconds=local.offset().local_minus_utc();
        let Some(bounds)=calendar::bounds_at(local) else {self.view.phase=Phase::Failed;return true;};
        if self.reader.is_none(){
            match ReportReader::spawn_exclusive_dashboard(dir,"local".into()) {
                Ok(reader)=>self.reader=Some(reader),
                Err(_)=>{self.view.phase=Phase::Failed;return true;}
            }
        }
        let Some(reader)=self.reader.as_mut() else{return false;};
        if reader.request(bounds).is_err(){
            self.reader=None;self.view.phase=Phase::Failed;return true;
        }
        self.view.phase=Phase::Loading;self.due=Some(now);true
    }
    pub(super) fn poll(&mut self,now:Instant)->bool {
        if self.due.is_none_or(|due|now<due){return false;}
        let result=self.reader.as_mut().map(ReportReader::poll);
        match result {
            Some(Ok(None))=>{self.due=Some(now+POLL);return false;}
            Some(Ok(Some(Ok(report))))=>{self.view.report=Some(Arc::new(report));self.view.phase=Phase::Ready;}
            Some(Ok(Some(Err(_))))=>{self.view.phase=Phase::Failed;}
            _=>{self.reader=None;self.view.phase=Phase::Failed;}
        }
        self.due=None;true
    }
    pub(super) fn close(&mut self) {
        self.reader=None;self.due=None;self.view.report=None;
        if self.view.phase!=Phase::Unavailable{self.view.phase=Phase::Idle;}
    }
}
