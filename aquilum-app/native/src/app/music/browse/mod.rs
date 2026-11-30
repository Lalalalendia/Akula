//! Separate, explicitly opened history mode. Never starts observation.
mod navigation; mod poll; mod view; mod lifecycle; mod search; mod query; mod deletion; mod entry; pub(super) mod export;
pub(super) use view::{Phase,Request,View}; pub(super) use export::ExportState; pub(super) use lifecycle::can_open; pub(super) use deletion::DeleteState;
use akula_music_storage::external::report::{dashboard::Dashboard,worker::{HistoryReply,HistoryTask,ReportReader}};
use query::Query;
use std::{collections::VecDeque,path::PathBuf,time::Instant};

const PAGE_SIZE:usize=25;
const PREVIOUS_LIMIT:usize=32;
#[derive(Default)]
pub(super) struct Browser {
    directory:Option<PathBuf>,
    view:View,
    reader:Option<ReportReader<HistoryReply,HistoryTask>>,
    export_cancel:Option<export::Cancel>,
    delete_generation:u64,
    retired:Option<ReportReader<Dashboard>>,
    current:Option<Query>,
    previous:VecDeque<Query>,
    pending:Option<Query>,
    due:Option<Instant>,
}
impl Browser {
    pub(super) fn configure(&mut self,directory:PathBuf) {
        self.directory=Some(directory);self.view.phase=Phase::Closed;
    }
    pub(super) fn view(&self)->View {self.view.clone()}
    pub(super) fn deadline(&self)->Option<Instant> {self.due}
}
