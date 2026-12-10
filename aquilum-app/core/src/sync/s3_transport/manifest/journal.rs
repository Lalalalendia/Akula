//! Durable root publication intent and phase tracking. Never performs remote I/O.
use super::{OperationId, S3HeadAttemptPhase, S3HeadError, VaultId};
use rusqlite::{params, Connection, OptionalExtension};
use std::path::Path;

pub struct S3HeadJournal {
    db: Connection,
}

impl S3HeadJournal {
    /// Only caller-selected private app-data, never a user vault path.
    pub fn open(path: &Path) -> Result<Self, S3HeadError> {
        let db = Connection::open(path)?;
        db.execute_batch(
            "PRAGMA journal_mode=WAL;
             PRAGMA synchronous=FULL;
             PRAGMA foreign_keys=ON;
             PRAGMA busy_timeout=5000;
             CREATE TABLE IF NOT EXISTS s3_head_attempts (
                 operation_id TEXT PRIMARY KEY NOT NULL,
                 vault_id TEXT NOT NULL,
                 head_key TEXT NOT NULL,
                 expected_etag TEXT,
                 pointer_json BLOB NOT NULL,
                 pointer_hash TEXT NOT NULL,
                 phase INTEGER NOT NULL CHECK(phase IN (0,1)),
                 published_etag TEXT
             );",
        )?;
        Ok(Self { db })
    }

    /// Persist the entire immutable CAS intent BEFORE a remote root PUT.
    /// Reusing an ID for different bytes, ETag or vault fails closed.
    pub(super) fn begin(
        &mut self,
        op: OperationId,
        vault: VaultId,
        key: &str,
        expected_etag: Option<&str>,
        pointer_bytes: &[u8],
    ) -> Result<bool, S3HeadError> {
        let hash = blake3::hash(pointer_bytes).to_hex().to_string();
        let tx = self.db.transaction()?;
        let original = tx.query_row(
            "SELECT vault_id, head_key, expected_etag, pointer_hash, pointer_json
               FROM s3_head_attempts WHERE operation_id=?1",
            params![op.to_string()],
            |row| Ok((
                row.get::<_, String>(0)?, row.get::<_, String>(1)?,
                row.get::<_, Option<String>>(2)?, row.get::<_, String>(3)?,
                row.get::<_, Vec<u8>>(4)?,
            )),
        ).optional()?;
        if let Some((old_vault, old_key, old_etag, old_hash, old_bytes)) = original {
            if old_vault != vault.to_string() || old_key != key
                || old_etag.as_deref() != expected_etag
                || old_hash != hash || old_bytes != pointer_bytes
            { return Err(S3HeadError::ConflictingOperation); }
            tx.commit()?;
            return Ok(false);
        }
        tx.execute(
            "INSERT INTO s3_head_attempts
                (operation_id,vault_id,head_key,expected_etag,pointer_json,pointer_hash,phase)
             VALUES (?1,?2,?3,?4,?5,?6,0)",
            params![op.to_string(), vault.to_string(), key, expected_etag, pointer_bytes, hash],
        )?;
        tx.commit()?;
        Ok(true)
    }

    pub(super) fn mark_published(&mut self, op: OperationId, etag: &str)
        -> Result<(), S3HeadError>
    {
        if etag.is_empty() { return Err(S3HeadError::InvalidManifest); }
        let count = self.db.execute(
            "UPDATE s3_head_attempts SET phase=1,published_etag=?2
               WHERE operation_id=?1 AND phase IN (0,1)",
            params![op.to_string(), etag],
        )?;
        if count != 1 { return Err(S3HeadError::ConflictingOperation); }
        Ok(())
    }

    pub fn phase(&self, op: OperationId)
        -> Result<Option<S3HeadAttemptPhase>, S3HeadError>
    {
        let state = self.db.query_row(
            "SELECT phase FROM s3_head_attempts WHERE operation_id=?1",
            params![op.to_string()], |row| row.get::<_, i64>(0),
        ).optional()?;
        match state {
            None => Ok(None),
            Some(0) => Ok(Some(S3HeadAttemptPhase::Prepared)),
            Some(1) => Ok(Some(S3HeadAttemptPhase::Published)),
            _ => Err(S3HeadError::InvalidManifest),
        }
    }
}
