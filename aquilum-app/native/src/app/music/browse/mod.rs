//! Separate, explicitly opened history mode. Never starts observation.
mod navigation; mod poll; mod view;
pub(super) use view::{Phase,Request,View,can_open};
use akula_music_storage::external::report::{dashboard::Dashboard,history::{HistoryPage,PageRequest},worker::ReportReader};
use std::{collections::VecDeque,path::PathBuf,time::Instant};

const PAGE_SIZE:usize=25;
const PREVIOUS_LIMIT:usize=32;
#[derive(Default)]
pub(super) struct Browser {
    directory:Option<PathBuf>,
    view:View,
    reader:Option<ReportReader<HistoryPage,PageRequest>>,
    retired:Option<ReportReader<Dashboard>>,
    current:Option<PageRequest>,
    previous:VecDeque<PageRequest>,
    pending:Option<PageRequest>,
    due:Option<Instant>,
}
impl Browser {
    pub(super) fn configure(&mut self,directory:PathBuf) {
        self.directory=Some(directory);self.view.phase=Phase::Closed;
    }
    pub(super) fn view(&self)->View {self.view.clone()}
    pub(super) fn deadline(&self)->Option<Instant> {self.due}
    pub(super) fn open(&mut self,retired:Option<ReportReader<Dashboard>>,now:Instant)->bool {
        if self.view.phase!=Phase::Closed || self.directory.is_none(){return false;}
        self.retired=retired;
        self.view=View{phase:Phase::Ready,..View::default()};
        self.first(now);true
    }
    pub(super) fn close(&mut self) {
        self.reader=None;self.retired=None;self.pending=None;self.current=None;
        self.previous.clear();self.due=None;
        self.view=View{phase:if self.directory.is_some(){Phase::Closed}else{Phase::Unavailable},..View::default()};
    }
}
