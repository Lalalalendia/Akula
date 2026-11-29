use rusqlite::{OptionalExtension, Transaction, params};
use super::StoreError;

pub(super) fn owned_outcome(
    tx: &Transaction<'_>,
    account: &str,
    id: &str,
) -> Result<Option<String>, StoreError> {
    tx.query_row(
        "SELECT outcome FROM session WHERE id=?1 AND account=?2",
        params![id,account],
        |r| r.get::<_,Option<String>>(0),
    ).optional()?.ok_or(StoreError::UnknownSession)
}
