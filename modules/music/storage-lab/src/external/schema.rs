use super::{APPLICATION_ID,VERSION};
use crate::StoreError;
use rusqlite::Transaction;

pub(super) fn readable(app:i64,version:i64)->bool {
    app==APPLICATION_ID && matches!(version,1|VERSION)
}

/// Transactional upgrade. Old v1 snapshots remain readable; a write owner
/// or confirmed individual deletion upgrades v1. Unknown versions fail closed.
pub(super) fn migrate(tx:&Transaction<'_>)->Result<(),StoreError> {
    let version:i64=tx.pragma_query_value(None,"user_version",|r|r.get(0))?;
    match version {
        1=>tx.execute_batch(include_str!("schema_v2.sql"))?,
        VERSION=>{},
        _=>return Err(StoreError::ForeignDatabase),
    }
    Ok(())
}
