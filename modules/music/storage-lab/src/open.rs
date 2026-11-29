use super::{APPLICATION_ID, VERSION, Store, StoreError};
use rusqlite::{Connection, TransactionBehavior};
use std::{path::Path, time::Duration};

impl Store {
    /// Dedicated local DB; no implicit interruption on raw open.
    pub fn open(path: &Path) -> Result<Self, StoreError> {
        let mut conn = Connection::open(path)?;
        conn.busy_timeout(Duration::from_secs(2))?;
        conn.pragma_update(None, "foreign_keys", "ON")?;
        {
            let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
            let app: i64 = tx.pragma_query_value(None, "application_id", |r| r.get(0))?;
            let version: i64 = tx.pragma_query_value(None, "user_version", |r| r.get(0))?;
            match (app, version) {
                (0, 0) => {
                    let objects: i64 = tx.query_row(
                        "SELECT COUNT(*) FROM sqlite_schema",
                        [],
                        |r| r.get(0),
                    )?;
                    if objects != 0 {
                        return Err(StoreError::ForeignDatabase);
                    }
                    tx.execute_batch(include_str!("schema.sql"))?;
                }
                (APPLICATION_ID, 1 | 2 | VERSION) => {}
                _ => return Err(StoreError::ForeignDatabase),
            }
            let version: i64 = tx.pragma_query_value(None, "user_version", |r| r.get(0))?;
            if version == 1 { tx.execute_batch(include_str!("schema_v2.sql"))?; }
            if version <= 2 { tx.execute_batch(include_str!("schema_v3.sql"))?; }
            tx.commit()?;
        }
        let mode: String = conn.query_row("PRAGMA journal_mode=WAL", [], |r| r.get(0))?;
        if !mode.eq_ignore_ascii_case("wal") {
            return Err(StoreError::ForeignDatabase);
        }
        conn.pragma_update(None, "synchronous", "FULL")?;
        Ok(Self { conn })
    }
}
