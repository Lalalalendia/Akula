use super::super::super::super::{ReportError,history::{HistoryPage,PageRequest,RowKey,read_history,export::Exported,
    groups::{GroupPage,GroupRequest,read_groups}}};
use super::super::super::super::super::writer::maintenance::{ClearError,delete_observation};
use std::path::Path;

/// Same exclusive background owner for pages, export and confirmed deletion.
pub type ExportTask=Box<dyn FnOnce(&Path,&str)->Result<Exported,ReportError>+Send>;
pub enum HistoryTask {Page(PageRequest),Groups(GroupRequest),Export(ExportTask),Delete(RowKey)}
pub enum HistoryReply {Page(HistoryPage),Groups(GroupPage),Export(Exported),Deleted(Result<bool,ClearError>)}
pub(super) fn run(directory:&Path,scope:&str,request:HistoryTask)->Result<HistoryReply,ReportError> {
    match request {
        HistoryTask::Page(request)=>read_history(directory,scope,request).map(HistoryReply::Page),
        HistoryTask::Groups(request)=>read_groups(directory,scope,request).map(HistoryReply::Groups),
        HistoryTask::Export(task)=>task(directory,scope).map(HistoryReply::Export),
        HistoryTask::Delete(key)=>Ok(HistoryReply::Deleted(delete_observation(directory,scope,key))),
    }
}
