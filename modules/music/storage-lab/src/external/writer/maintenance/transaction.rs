use super::ClearError;
use super::super::owner::Owner;
use super::super::super::schema;
use crate::{StoreError,valid_text};
use rusqlite::{Connection,OpenFlags,Transaction,TransactionBehavior};
use std::{fs,io,path::Path,time::Duration};

pub(super) fn with_history<T>(directory:&Path,scope:&str,
    action:impl FnOnce(&Transaction<'_>)->Result<T,ClearError>)->Result<Option<T>,ClearError>
{
    valid_text(scope,128)?;
    let owner=Owner::acquire(directory).map_err(ClearError::Owner)?;
    match fs::symlink_metadata(&owner.database) {
        Ok(m) if m.is_file()=>{},
        Ok(_)=>return Err(ClearError::InvalidFile),
        Err(e) if e.kind()==io::ErrorKind::NotFound=>return Ok(None),
        Err(e)=>return Err(e.into()),
    }
    let mut conn=Connection::open_with_flags(&owner.database,OpenFlags::SQLITE_OPEN_READ_WRITE)?;
    conn.busy_timeout(Duration::from_secs(2))?;
    conn.pragma_update(None,"foreign_keys","ON")?;
    conn.pragma_update(None,"synchronous","FULL")?;
    let tx=conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let app:i64=tx.pragma_query_value(None,"application_id",|r|r.get(0))?;
    let version:i64=tx.pragma_query_value(None,"user_version",|r|r.get(0))?;
    if !schema::readable(app,version){return Err(StoreError::ForeignDatabase.into());}
    let result=action(&tx)?;
    tx.commit()?;
    Ok(Some(result))
}
