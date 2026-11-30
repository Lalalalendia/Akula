//! Explicit logical history deletion, coordinated with the actual writer.
mod task; mod transaction; mod individual;
pub use task::{ClearTask,TaskError}; pub use individual::delete_observation;

use super::Failure;
use crate::StoreError;
use rusqlite::params;
use std::{io,path::Path};
use transaction::with_history;

#[derive(Clone,Copy,Debug,Default,Eq,PartialEq)]
pub struct ClearReceipt {
    pub existed:bool,
    pub sessions_deleted:usize,
    pub observations_deleted:i64,
}

#[derive(Debug)]
pub enum ClearError {
    Owner(Failure),
    Store(StoreError),
    Io(io::Error),
    InvalidFile,
}
impl From<StoreError> for ClearError {
    fn from(e:StoreError)->Self {Self::Store(e)}
}
impl From<rusqlite::Error> for ClearError {
    fn from(e:rusqlite::Error)->Self {Self::Store(e.into())}
}
impl From<io::Error> for ClearError {
    fn from(e:io::Error)->Self {Self::Io(e)}
}

/// Call only after explicit user confirmation, outside the UI thread.
/// The cooperative owner lock is held from existence check through commit
/// and connection teardown. No database creation, format migration,
/// automatic retries or new observation session. The owner lock file may
/// be created even if the history is absent; never remove a live lock file.
/// Deletion is logical, not secure erase. An existing reader snapshot can
/// still contain old data; the host must invalidate its cached reports.
pub fn clear_history(directory:&Path,scope:&str)->Result<ClearReceipt,ClearError> {
    Ok(with_history(directory,scope,|tx| {
        let observations_deleted:i64=tx.query_row(
            "SELECT COUNT(*) FROM observation o JOIN observation_session s ON s.id=o.session_id WHERE s.scope=?1",
            params![scope],|r|r.get(0))?;
        let sessions_deleted=tx.execute("DELETE FROM observation_session WHERE scope=?1",params![scope])?;
        Ok(ClearReceipt{existed:true,sessions_deleted,observations_deleted})
    })?.unwrap_or_default())
}
