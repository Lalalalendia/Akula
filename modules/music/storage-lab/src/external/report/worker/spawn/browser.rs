use super::{Lease,ReaderError,ReportReader,valid_text};
use super::super::super::{ReportError,history::{HistoryPage,PageRequest,read_history,export::Exported}};
use std::path::{Path,PathBuf};

/// Browser-only request. The export callback owns the destination and runs
/// on the same exclusive owner as pages; no second reader or detached lease.
pub type ExportTask=Box<dyn FnOnce(&Path,&str)->Result<Exported,ReportError>+Send>;
pub enum HistoryTask {Page(PageRequest),Export(ExportTask)}
pub enum HistoryReply {Page(HistoryPage),Export(Exported)}

fn run(directory:&Path,scope:&str,request:HistoryTask)->Result<HistoryReply,ReportError> {
    match request {
        HistoryTask::Page(request)=>read_history(directory,scope,request).map(HistoryReply::Page),
        HistoryTask::Export(task)=>task(directory,scope).map(HistoryReply::Export),
    }
}
impl ReportReader<HistoryReply,HistoryTask> {
    pub fn spawn_exclusive_browser(directory:PathBuf,scope:String)->Result<Self,ReaderError> {
        valid_text(&scope,128).map_err(|_|ReaderError::InvalidScope)?;
        Self::spawn_inner(directory,scope,Some(Lease::acquire()?),run)
    }
}
