//! Stage 04g-3b-0: durable, inert preservation of already-verified originals.
//!
//! The backup is a SQLite BLOB in a *host-selected app-data database*, never
//! in the synced workspace. SQLite WAL + FULL synchronous protects committed
//! preimages across process restarts. Persisting bytes here is NOT a verified
//! source-file read and never authorizes a local overwrite or a VaultPort
//! PreservationReceipt. No mutation executor calls this module yet.
//!
//! The host must later bind it to the pinned root, editor admission, expected
//! on-disk hash and exclusive File Gate operation. This module cannot itself
//! prove those conditions or the integrity of the underlying storage device.

use super::pinned_read::PinnedFileIdentity;
use super::{OperationId, SyncRelativePath};
use rusqlite::{params, Connection, OptionalExtension, TransactionBehavior};
use std::path::Path;

const SCHEMA_VERSION: i64 = 2;
pub(crate) const MAX_PROTECTED_ORIGINAL_BYTES: usize = 32 * 1024 * 1024;

#[derive(Debug)]
pub(crate) enum ProtectionStoreError {
    Sqlite(rusqlite::Error),
    UnsupportedSchema(i64),
    WrongContentHash,
    TooLarge,
    OperationCollision,
    CorruptedRecord,
    UnboundOriginal,
    Io(std::io::Error),
}

impl From<std::io::Error> for ProtectionStoreError {
    fn from(error: std::io::Error) -> Self {
        Self::Io(error)
    }
}

impl From<rusqlite::Error> for ProtectionStoreError {
    fn from(error: rusqlite::Error) -> Self {
        Self::Sqlite(error)
    }
}

pub(crate) type ProtectionResult<T> = Result<T, ProtectionStoreError>;

#[derive(Debug, Clone, Copy, Eq, PartialEq)]
pub(crate) enum ProtectionOutcome {
    Stored,
    AlreadyStored,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct ProtectedOriginal {
    pub operation_id: OperationId,
    pub path: SyncRelativePath,
    pub content_hash: String,
    pub bytes: Vec<u8>,
}

/// A durable provenance claim, still NOT a mutation capability.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct BoundProtectedOriginal {
    pub original: ProtectedOriginal,
    pub root: PinnedFileIdentity,
    pub file: PinnedFileIdentity,
}

/// Does not implement VaultPort, expose PreservationReceipt or hold permission
/// to write any user document. Intended only for a future trusted host bridge.
#[allow(dead_code)]
pub(crate) struct SqliteProtectionStore {
    connection: Connection,
    database_path: std::path::PathBuf,
}

#[allow(dead_code)]
impl SqliteProtectionStore {
    /// Caller supplies a trusted private app-data path OUTSIDE the workspace.
    /// Never derive this path from a remote manifest or SyncRelativePath.
    pub(crate) fn open(app_data_database: &Path) -> ProtectionResult<Self> {
        let connection = Connection::open(app_data_database)?;
        connection.execute_batch(
            "PRAGMA journal_mode = WAL;
             PRAGMA synchronous = FULL;
             PRAGMA foreign_keys = ON;
             PRAGMA busy_timeout = 5000;",
        )?;
        let version: i64 = connection.query_row("PRAGMA user_version", [], |row| row.get(0))?;
        match version {
            0 => connection.execute_batch(
                "BEGIN IMMEDIATE;
                 CREATE TABLE protected_originals (
                    operation_id TEXT PRIMARY KEY NOT NULL,
                    relative_path TEXT NOT NULL,
                    content_hash TEXT NOT NULL,
                    byte_length INTEGER NOT NULL
                        CHECK (byte_length BETWEEN 0 AND 33554432),
                    original_bytes BLOB NOT NULL
                 );
                 CREATE TABLE bound_preimages (
                    operation_id TEXT PRIMARY KEY NOT NULL
                        REFERENCES protected_originals(operation_id),
                    root_device TEXT NOT NULL,
                    root_file TEXT NOT NULL,
                    source_device TEXT NOT NULL,
                    source_file TEXT NOT NULL
                 );
                 PRAGMA user_version = 2;
                 COMMIT;",
            )?,
            1 => connection.execute_batch(
                "BEGIN IMMEDIATE;
                 CREATE TABLE bound_preimages (
                    operation_id TEXT PRIMARY KEY NOT NULL
                        REFERENCES protected_originals(operation_id),
                    root_device TEXT NOT NULL,
                    root_file TEXT NOT NULL,
                    source_device TEXT NOT NULL,
                    source_file TEXT NOT NULL
                 );
                 PRAGMA user_version = 2;
                 COMMIT;",
            )?,
            SCHEMA_VERSION => (),
            other => return Err(ProtectionStoreError::UnsupportedSchema(other)),
        };
        let database_path = std::fs::canonicalize(app_data_database)?;
        Ok(Self { connection, database_path })
    }

    /// Read a previously committed protected original after a cold restart.
    /// Never create or migrate an app-data database from a recovery/UI read.
    /// This object does not grant File Gate, S3 apply, or baseline authority.
    pub(crate) fn open_existing_read_only(
        app_data_database: &Path,
    ) -> ProtectionResult<Self> {
        let connection = Connection::open_with_flags(
            app_data_database,
            rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY
                | rusqlite::OpenFlags::SQLITE_OPEN_NO_MUTEX,
        )?;
        connection.execute_batch(
            "PRAGMA query_only = ON;
             PRAGMA foreign_keys = ON;
             PRAGMA busy_timeout = 250;",
        )?;
        let version: i64 = connection.query_row(
            "PRAGMA user_version", [], |row| row.get(0),
        )?;
        if version != SCHEMA_VERSION {
            return Err(ProtectionStoreError::UnsupportedSchema(version));
        }
        let database_path = std::fs::canonicalize(app_data_database)?;
        Ok(Self { connection, database_path })
    }

    pub(crate) fn database_path(&self) -> &Path {
        &self.database_path
    }

    /// An atomic original+identity binding. Unbound v1 records are never
    /// promoted into "host proven" data merely because the bytes match.
    /// Only RegisteredReadAdmission may call this after pinned-file checks.
    pub(super) fn store_bound_preimage(
        &mut self,
        operation_id: OperationId,
        path: &SyncRelativePath,
        expected_hash: &str,
        bytes: &[u8],
        root: PinnedFileIdentity,
        file: PinnedFileIdentity,
    ) -> ProtectionResult<ProtectionOutcome> {
        if bytes.len() > MAX_PROTECTED_ORIGINAL_BYTES {
            return Err(ProtectionStoreError::TooLarge);
        }
        if blake3::hash(bytes).to_hex().as_str() != expected_hash {
            return Err(ProtectionStoreError::WrongContentHash);
        }
        let transaction =
            self.connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let old = load_one(&transaction, operation_id)?;
        let outcome = if let Some(existing) = old {
            require_matching_original(&existing, path, expected_hash, bytes, ProtectionStoreError::OperationCollision)?;
            let provenance = load_binding(&transaction, operation_id)?;
            if provenance != Some((root, file)) {
                return Err(ProtectionStoreError::OperationCollision);
            }
            ProtectionOutcome::AlreadyStored
        } else {
            transaction.execute(
                "INSERT INTO protected_originals
                 (operation_id, relative_path, content_hash, byte_length, original_bytes)
                 VALUES (?1, ?2, ?3, ?4, ?5)",
                params![
                    operation_id.to_string(), path.as_str(), expected_hash,
                    bytes.len() as i64, bytes,
                ],
            )?;
            transaction.execute(
                "INSERT INTO bound_preimages
                 (operation_id, root_device, root_file, source_device, source_file)
                 VALUES (?1, ?2, ?3, ?4, ?5)",
                params![
                    operation_id.to_string(), encode_id(root.device),
                    encode_id(root.file), encode_id(file.device), encode_id(file.file)
                ],
            )?;
            ProtectionOutcome::Stored
        };
        transaction.commit()?;
        self.verify_committed_preimage(operation_id, path, expected_hash, bytes, root, file)?;
        Ok(outcome)
    }

    /// A reloaded durable record, NOT a PreservationReceipt.
    fn verify_committed_preimage(&self, operation_id: OperationId, path: &SyncRelativePath, expected_hash: &str, bytes: &[u8], root: PinnedFileIdentity, file: PinnedFileIdentity) -> ProtectionResult<()> {
        let verified = self.read_bound_preimage(operation_id)?
            .ok_or(ProtectionStoreError::CorruptedRecord)?;
        require_matching_original(&verified.original, path, expected_hash, bytes, ProtectionStoreError::CorruptedRecord)?;
        if verified.root != root || verified.file != file
        {
            return Err(ProtectionStoreError::CorruptedRecord);
        }
        Ok(())
    }

    pub(crate) fn read_bound_preimage(
        &self,
        id: OperationId,
    ) -> ProtectionResult<Option<BoundProtectedOriginal>> {
        let Some(original) = load_one(&self.connection, id)? else {
            return Ok(None);
        };
        let Some((root, file)) = load_binding(&self.connection, id)? else {
            return Err(ProtectionStoreError::UnboundOriginal);
        };
        Ok(Some(BoundProtectedOriginal { original, root, file }))
    }

    /// Persists a supplied preimage after checking BLAKE3, in a FULL-sync
    /// SQLite transaction. It does NOT assert the bytes still belong to a
    /// registered workspace file: only an OS-pinned host reader can do that.
    ///
    /// Same operation ID/path/hash/bytes is idempotent; any other reuse of
    /// this ID fails without touching the existing original.
    pub(crate) fn store_preimage(
        &mut self,
        operation_id: OperationId,
        path: &SyncRelativePath,
        expected_hash: &str,
        bytes: &[u8],
    ) -> ProtectionResult<ProtectionOutcome> {
        if bytes.len() > MAX_PROTECTED_ORIGINAL_BYTES {
            return Err(ProtectionStoreError::TooLarge);
        }
        let calculated = blake3::hash(bytes).to_hex().to_string();
        if calculated != expected_hash {
            return Err(ProtectionStoreError::WrongContentHash);
        }

        let transaction =
            self.connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
        if let Some(existing) = load_one(&transaction, operation_id)? {
            require_matching_original(&existing, path, expected_hash, bytes, ProtectionStoreError::OperationCollision)?;
            return Ok(ProtectionOutcome::AlreadyStored);
        }
        transaction.execute(
            "INSERT INTO protected_originals
             (operation_id, relative_path, content_hash, byte_length, original_bytes)
             VALUES (?1, ?2, ?3, ?4, ?5)",
            params![
                operation_id.to_string(),
                path.as_str(),
                expected_hash,
                bytes.len() as i64,
                bytes,
            ],
        )?;
        transaction.commit()?;

        // The committed backup must be readable and exactly match its digest
        // before any higher-level host may rely on this persistence result.
        let after = load_one(&self.connection, operation_id)?
            .ok_or(ProtectionStoreError::CorruptedRecord)?;
        require_matching_original(&after, path, expected_hash, bytes, ProtectionStoreError::CorruptedRecord)?;
        Ok(ProtectionOutcome::Stored)
    }

    /// A validated copy, not an authority-bearing receipt.
    pub(crate) fn read_preimage(
        &self,
        operation_id: OperationId,
    ) -> ProtectionResult<Option<ProtectedOriginal>> {
        load_one(&self.connection, operation_id)
    }
}

fn require_matching_original(original: &ProtectedOriginal, path: &SyncRelativePath, expected_hash: &str, bytes: &[u8], error: ProtectionStoreError) -> ProtectionResult<()> {
    if original.path != *path || original.content_hash != expected_hash || original.bytes != bytes {
        return Err(error);
    }
    Ok(())
}

fn encode_id(value: u64) -> String {
    format!("{value:016x}")
}

fn parse_id(raw: &str) -> ProtectionResult<u64> {
    let value = u64::from_str_radix(raw, 16)
        .map_err(|_| ProtectionStoreError::CorruptedRecord)?;
    if raw != encode_id(value) {
        return Err(ProtectionStoreError::CorruptedRecord);
    }
    Ok(value)
}

fn load_binding(
    connection: &Connection,
    id: OperationId,
) -> ProtectionResult<Option<(PinnedFileIdentity, PinnedFileIdentity)>> {
    let row: Option<(String, String, String, String)> = connection.query_row(
        "SELECT root_device, root_file, source_device, source_file
         FROM bound_preimages WHERE operation_id = ?1",
        [id.to_string()],
        |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?)),
    ).optional()?;
    let Some((root_device, root_file, file_device, file_index)) = row else {
        return Ok(None);
    };
    Ok(Some((
        PinnedFileIdentity { device: parse_id(&root_device)?, file: parse_id(&root_file)? },
        PinnedFileIdentity { device: parse_id(&file_device)?, file: parse_id(&file_index)? },
    )))
}

fn load_one(
    connection: &Connection,
    id: OperationId,
) -> ProtectionResult<Option<ProtectedOriginal>> {
    let record: Option<(String, String, i64, Vec<u8>)> = connection.query_row(
        "SELECT relative_path, content_hash, byte_length, original_bytes
         FROM protected_originals WHERE operation_id = ?1",
        [id.to_string()],
        |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?)),
    ).optional()?;
    let Some((raw_path, content_hash, stored_len, bytes)) = record else {
        return Ok(None);
    };
    if bytes.len() > MAX_PROTECTED_ORIGINAL_BYTES
        || stored_len != bytes.len() as i64
        || content_hash != blake3::hash(&bytes).to_hex().to_string()
    {
        return Err(ProtectionStoreError::CorruptedRecord);
    }
    let path = SyncRelativePath::parse(&raw_path)
        .map_err(|_| ProtectionStoreError::CorruptedRecord)?;
    if path.as_str() != raw_path {
        return Err(ProtectionStoreError::CorruptedRecord);
    }
    Ok(Some(ProtectedOriginal {
        operation_id: id,
        path,
        content_hash,
        bytes,
    }))
}

#[cfg(test)]
mod tests {
    include!("protection_store_tests.rs");
}
