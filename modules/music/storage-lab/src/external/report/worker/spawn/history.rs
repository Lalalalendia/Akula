use super::{Lease,ReaderError,ReportReader,valid_text};
use super::super::super::history::{HistoryPage,PageRequest,read_history};
use std::path::{Path,PathBuf};
use super::super::super::{ReportError,history::export::Exported};

impl ReportReader<HistoryPage,PageRequest> {
    /// Shares the native dashboard reader's process-wide admission.
    /// Drop releases admission only when an in-flight query actually ends.
    pub fn spawn_exclusive_history(directory:PathBuf,scope:String)->Result<Self,ReaderError> {
        valid_text(&scope,128).map_err(|_|ReaderError::InvalidScope)?;
        Self::spawn_inner(directory,scope,Some(Lease::acquire()?),read_history)
    }
}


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
