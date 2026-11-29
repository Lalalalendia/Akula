//! Explicit refresh of committed estimates; independent of media selection.
pub(super) mod calendar;
use akula_music_storage::external::{ExternalTotals,report::{Report,worker::ReportReader}};
use chrono::{DateTime,FixedOffset,Local,Utc};
use std::{path::PathBuf,time::{Duration,Instant}};

const POLL:Duration=Duration::from_millis(100);
#[derive(Clone,Copy,Debug,Default,Eq,PartialEq)]
pub(super) enum Period {#[default] Day,Week,Month,AllTime}
impl Period {
    pub(super) const ALL:[Self;4]=[Self::Day,Self::Week,Self::Month,Self::AllTime];
    pub(super) fn key(self)->&'static str {
        match self {Self::Day=>"musicPreview.reportDay",Self::Week=>"musicPreview.reportWeek",
            Self::Month=>"musicPreview.reportMonth",Self::AllTime=>"musicPreview.reportAll"}
    }
}
#[derive(Clone,Copy,Debug,Eq,PartialEq)]
pub(super) enum Request {Refresh,Select(Period)}
#[derive(Clone,Copy,Debug,Default,Eq,PartialEq)]
pub(super) enum Phase {#[default] Unavailable,Idle,Loading,Ready,Failed}
#[derive(Clone,Copy,Debug,Default,Eq,PartialEq)]
pub(super) struct View {
    pub(super) phase:Phase,
    pub(super) period:Period,
    pub(super) report:Option<Report>,
    offset_seconds:i32,
}
impl View {
    pub(super) fn totals(self)->Option<ExternalTotals> {
        let r=self.report?.totals;
        Some(match self.period {Period::Day=>r.day,Period::Week=>r.week,
            Period::Month=>r.month,Period::AllTime=>r.all_time})
    }
    pub(super) fn as_of(self)->Option<String> {
        let timestamp=self.report?.bounds.end_ms.checked_sub(1)?;
        let offset=FixedOffset::east_opt(self.offset_seconds)?;
        Some(DateTime::<Utc>::from_timestamp_millis(timestamp)?.with_timezone(&offset)
            .format("%Y-%m-%d %H:%M:%S %:z").to_string())
    }
}
#[derive(Default)]
pub(super) struct Reports {
    directory:Option<PathBuf>,
    reader:Option<ReportReader>,
    view:View,
    due:Option<Instant>,
}
impl Reports {
    pub(super) fn configure(&mut self,dir:PathBuf) {
        self.directory=Some(dir);self.view.phase=Phase::Idle;
    }
    pub(super) fn view(&self)->View {self.view}
    pub(super) fn deadline(&self)->Option<Instant> {self.due}
    pub(super) fn action(&mut self,request:Request,now:Instant)->bool {
        match request {
            Request::Select(period) if self.view.report.is_some() && self.view.period!=period=>{
                self.view.period=period;true
            }
            Request::Select(_)=>false,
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
            match ReportReader::spawn_exclusive(dir,"local".into()) {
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
            Some(Ok(Some(Ok(report))))=>{self.view.report=Some(report);self.view.phase=Phase::Ready;}
            Some(Ok(Some(Err(_))))=>{self.view.phase=Phase::Failed;}
            _=>{self.reader=None;self.view.phase=Phase::Failed;}
        }
        self.due=None;true
    }
    pub(super) fn close(&mut self) {
        self.reader=None;self.due=None;
        if self.view.phase==Phase::Loading{self.view.phase=Phase::Idle;}
    }
}
