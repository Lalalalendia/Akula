use super::{ReportError};
use super::super::{APPLICATION_ID,VERSION};
use crate::StoreError;
use rusqlite::{Connection,OpenFlags};
use std::{fs,io,path::Path,time::Duration};

/// Share the same read-only identity check and committed snapshot for
/// every report type. Never initialize or migrate the history database.
pub(super) fn read<T>(directory:&Path,query:impl FnOnce(&Connection)->Result<T,ReportError>)
    ->Result<Option<T>,ReportError>
{
    let dir=fs::canonicalize(directory)?;
    if !dir.is_dir(){return Err(ReportError::InvalidDirectory);}
    let path=dir.join("external-history.sqlite3");
    match fs::symlink_metadata(&path) {
        Ok(m) if m.is_file()=>{},
        Ok(_)=>return Err(ReportError::InvalidFile),
        Err(e) if e.kind()==io::ErrorKind::NotFound=>return Ok(None),
        Err(e)=>return Err(e.into()),
    }
    let mut conn=Connection::open_with_flags(&path,OpenFlags::SQLITE_OPEN_READ_ONLY)?;
    conn.busy_timeout(Duration::from_secs(2))?;
    let tx=conn.transaction()?;
    let app:i64=tx.pragma_query_value(None,"application_id",|r|r.get(0))?;
    let version:i64=tx.pragma_query_value(None,"user_version",|r|r.get(0))?;
    if (app,version)!=(APPLICATION_ID,VERSION){return Err(StoreError::ForeignDatabase.into());}
    let result=query(&tx)?;
    tx.commit()?;
    Ok(Some(result))
}
