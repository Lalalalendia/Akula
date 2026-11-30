use super::{Lease,ReaderError,ReportReader,valid_text};
use super::super::super::history::{HistoryPage,PageRequest,read_history};
use std::path::PathBuf;

impl ReportReader<HistoryPage,PageRequest> {
    /// Shares the native dashboard reader's process-wide admission.
    /// Drop releases admission only when an in-flight query actually ends.
    pub fn spawn_exclusive_history(directory:PathBuf,scope:String)->Result<Self,ReaderError> {
        valid_text(&scope,128).map_err(|_|ReaderError::InvalidScope)?;
        Self::spawn_inner(directory,scope,Some(Lease::acquire()?),read_history)
    }
}
