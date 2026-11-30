//! Separate, explicitly opened history mode. Never starts observation.
mod navigation; mod poll; mod view; mod lifecycle; mod search; pub(super) mod export;
pub(super) use view::{Phase,Request,View}; pub(super) use export::ExportState; pub(super) use lifecycle::can_open;
use akula_music_storage::external::report::{dashboard::Dashboard,history::PageRequest,worker::{HistoryReply,HistoryTask,ReportReader}};
use std::{collections::VecDeque,path::PathBuf,time::Instant};

const PAGE_SIZE:usize=25;
const PREVIOUS_LIMIT:usize=32;
#[derive(Default)]
pub(super) struct Browser {
    directory:Option<PathBuf>,
    view:View,
    reader:Option<ReportReader<HistoryReply,HistoryTask>>,
    export_cancel:Option<export::Cancel>,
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
}
