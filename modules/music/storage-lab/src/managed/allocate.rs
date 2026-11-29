use crate::{Store, StoreError};
use rusqlite::TransactionBehavior;
use std::num::NonZeroU64;

/// Called only after exclusive directory lock acquisition. Allocate and
/// recover atomically, retaining confirmed frame counters verbatim.
pub(super) fn claim(store:&mut Store)->Result<(NonZeroU64,usize),StoreError> {
    let tx=store.conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
    // Raw legacy APIs can have inserted greater owner IDs after migration.
    let last:i64=tx.query_row(
        "SELECT MAX(last_owner,COALESCE((SELECT MAX(owner) FROM frame_counter),0))
         FROM owner_sequence WHERE singleton=1",[],|r|r.get(0))?;
    let next=last.checked_add(1).filter(|n|*n>0).ok_or(StoreError::Conflict)?;
    let owner=NonZeroU64::new(next as u64).ok_or(StoreError::Conflict)?;
    tx.execute("UPDATE owner_sequence SET last_owner=?1 WHERE singleton=1",[next])?;
    let recovered=tx.execute(
        "UPDATE session SET outcome='interrupted' WHERE outcome IS NULL
         AND EXISTS(SELECT 1 FROM managed_session m WHERE m.session_id=session.id)",[])?;
    tx.commit()?;
    Ok((owner,recovered))
}
