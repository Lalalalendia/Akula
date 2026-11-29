//! Explicit logical history deletion, coordinated with the actual writer.
mod task;
pub use task::{ClearTask,TaskError};

use super::{Failure,owner::Owner};
use super::super::{APPLICATION_ID,VERSION};
use crate::{StoreError,valid_text};
use rusqlite::{Connection,OpenFlags,TransactionBehavior,params};
use std::{fs,io,path::Path,time::Duration};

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
    valid_text(scope,128)?;
    let owner=Owner::acquire(directory).map_err(ClearError::Owner)?;
    match fs::symlink_metadata(&owner.database) {
        Ok(m) if m.is_file()=>{},
        Ok(_)=>return Err(ClearError::InvalidFile),
        Err(e) if e.kind()==io::ErrorKind::NotFound=>return Ok(ClearReceipt::default()),
        Err(e)=>return Err(e.into()),
    }
    let mut conn=Connection::open_with_flags(&owner.database,OpenFlags::SQLITE_OPEN_READ_WRITE)?;
    conn.busy_timeout(Duration::from_secs(2))?;
    conn.pragma_update(None,"foreign_keys","ON")?;
    conn.pragma_update(None,"synchronous","FULL")?;
    let tx=conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let app:i64=tx.pragma_query_value(None,"application_id",|r|r.get(0))?;
    let version:i64=tx.pragma_query_value(None,"user_version",|r|r.get(0))?;
    if (app,version)!=(APPLICATION_ID,VERSION){return Err(StoreError::ForeignDatabase.into());}
    let observations_deleted:i64=tx.query_row(
        "SELECT COUNT(*) FROM observation o JOIN observation_session s ON s.id=o.session_id WHERE s.scope=?1",
        params![scope],|r|r.get(0))?;
    let sessions_deleted=tx.execute("DELETE FROM observation_session WHERE scope=?1",params![scope])?;
    tx.commit()?;
    Ok(ClearReceipt{existed:true,sessions_deleted,observations_deleted})
}
