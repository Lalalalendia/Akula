use super::{ClearError,transaction::with_history};
use super::super::super::{report::history::RowKey,schema};
use crate::StoreError;
use rusqlite::params;
use std::path::Path;

/// Delete exactly one displayed receipt by scoped durable identity. Retire
/// the affected session in the same transaction so deleting its tail cannot
/// resurrect an old key; other receipts and session IDs stay unchanged.
/// Only after explicit confirmation and writer teardown. Logical deletion.
pub fn delete_observation(directory:&Path,scope:&str,key:RowKey)->Result<bool,ClearError> {
    if key.session_id<=0 || key.seq<=0 || key.observed_at_ms<0 {
        return Err(StoreError::InvalidInput.into());
    }
    Ok(with_history(directory,scope,|tx| {
        let deleted=tx.execute(
            "DELETE FROM observation WHERE session_id=?1 AND seq=?2 AND observed_at_ms=?3
             AND EXISTS(SELECT 1 FROM observation_session WHERE id=?1 AND scope=?4)",
            params![key.session_id,key.seq,key.observed_at_ms,scope])?;
        if deleted==0 {return Ok(false);}
        if deleted!=1 {return Err(StoreError::Conflict.into());}
        schema::migrate(tx)?;
        tx.execute("INSERT OR IGNORE INTO observation_retired_session(id) VALUES(?1)",[key.session_id])?;
        Ok(true)
    })?.unwrap_or(false))
}
