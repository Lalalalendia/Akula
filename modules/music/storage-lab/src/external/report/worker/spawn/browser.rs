use super::{Lease,ReaderError,ReportReader,valid_text};
use std::path::PathBuf;
mod task; pub use task::{HistoryReply,HistoryTask};

impl ReportReader<HistoryReply,HistoryTask> {
    pub fn spawn_exclusive_browser(directory:PathBuf,scope:String)->Result<Self,ReaderError> {
        valid_text(&scope,128).map_err(|_|ReaderError::InvalidScope)?;
        Self::spawn_inner(directory,scope,Some(Lease::acquire()?),task::run)
    }
}
