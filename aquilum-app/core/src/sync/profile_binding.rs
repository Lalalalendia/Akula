//! SYNC-05e-2: inert, app-private binding between one registered local root
//! and one explicitly selected shared S3 vault/profile.
//!
//! UI-state workspace UUIDs are machine-local and MUST NOT double as the
//! shared remote VaultId. This SQLite record keeps those identities separate.
//! It does not hold AWS credentials, authenticate a remote publisher, grant
//! mutation rights, bootstrap an absent S3 root, or advance a sync baseline.
//!
//! The host must independently fetch the verified S3 head, obtain user consent,
//! and bind an app-data database outside the workspace. Neither the digest
//! nor possession of this record is authorization to sync or write files.

mod appdata_location;
mod binding_validation;

use super::{
    RegisteredReadAdmission, S3ConnectionProfile, S3Keyspace,
    S3VerifiedHead, VaultId, VaultPortError,
};
use rusqlite::{params, Connection, OptionalExtension, TransactionBehavior};
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};
use uuid::Uuid;

const SCHEMA_VERSION: i64 = 1;

#[derive(Debug)]
pub(crate) enum S3BindingError {
    Admission(VaultPortError),
    Sqlite(rusqlite::Error),
    Io(std::io::Error),
    InvalidProfile,
    UnverifiedHead,
    BindingConflict,
    InvalidStoreLocation,
    CorruptedBinding,
    UnsupportedSchema(i64),
}

impl From<VaultPortError> for S3BindingError {
    fn from(error: VaultPortError) -> Self { Self::Admission(error) }
}
impl From<rusqlite::Error> for S3BindingError {
    fn from(error: rusqlite::Error) -> Self { Self::Sqlite(error) }
}
impl From<std::io::Error> for S3BindingError {
    fn from(error: std::io::Error) -> Self { Self::Io(error) }
}

/// This is a durable *configuration record*, not a capability token.
/// A scoped S3 root may be shared by multiple independent app-data databases,
/// but a single app-data database never binds it to two different workspaces.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct RegisteredS3Binding {
    pub workspace_id: Uuid,
    pub local_root_path: String,
    pub local_root_device: u64,
    pub local_root_file: u64,
    pub profile_id: String,
    pub vault_id: VaultId,
    pub bucket: String,
    pub region: String,
    pub endpoint: Option<String>,
    pub force_path_style: bool,
    pub remote_head_key: String,
}

impl RegisteredS3Binding {
    fn scope_hash(&self) -> Result<String, S3BindingError> {
        // The *remote namespace*, not a local registration UUID, identifies
        // one logical S3 vault. The fingerprint is for collision checks only.
        let bytes = serde_json::to_vec(&(
            &self.bucket, &self.region, &self.endpoint,
            self.force_path_style, &self.remote_head_key,
        )).map_err(|_| S3BindingError::CorruptedBinding)?;
        Ok(blake3::hash(&bytes).to_hex().to_string())
    }

    pub(crate) fn matches_remote(
        &self,
        profile: &S3ConnectionProfile,
        keyspace: &S3Keyspace,
    ) -> bool {
        self.vault_id == keyspace.vault_id()
            && self.bucket == profile.bucket
            && self.region == profile.region
            && self.endpoint == profile.endpoint
            && self.force_path_style == profile.force_path_style
            && self.remote_head_key == keyspace.current_head_key()
    }
}

pub(crate) struct SqliteRegisteredS3Bindings {
    connection: Connection,
    database_path: PathBuf,
}

impl SqliteRegisteredS3Bindings {
    /// Refuse any app-data path inside the Core-registered workspace, including
    /// a symlinked directory. This is a *negative guard*, not an interprocess
    /// lease on the app-data pathname. No production write authority follows.
    pub(crate) fn open(
        admission: &RegisteredReadAdmission<'_>,
        database_path: &Path,
    ) -> Result<Self, S3BindingError> {
        admission.recheck_registered_root()?;
        validate_appdata_location(admission, database_path)?;
        let connection = Connection::open(database_path)?;
        connection.execute_batch(
            "PRAGMA journal_mode = WAL;
             PRAGMA synchronous = FULL;
             PRAGMA foreign_keys = ON;
             PRAGMA busy_timeout = 5000;",
        )?;
        let version: i64 = connection.query_row("PRAGMA user_version", [], |r| r.get(0))?;
        match version {
            0 => connection.execute_batch(
                "BEGIN IMMEDIATE;
                 CREATE TABLE registered_s3_bindings (
                     workspace_id TEXT PRIMARY KEY NOT NULL,
                     profile_id TEXT NOT NULL UNIQUE,
                     remote_scope_hash TEXT NOT NULL UNIQUE,
                     record_json BLOB NOT NULL,
                     record_hash TEXT NOT NULL
                 );
                 PRAGMA user_version = 1;
                 COMMIT;",
            )?,
            SCHEMA_VERSION => {}
            other => return Err(S3BindingError::UnsupportedSchema(other)),
        };
        admission.recheck_registered_root()?;
        Ok(Self { connection, database_path: database_path.to_path_buf() })
    }

    /// Cold recovery must never create a fresh profile DB or silently migrate
    /// an older schema. No network request, binding mutation, or S3 authority.
    #[allow(dead_code)]
    pub(crate) fn open_existing_read_only(
        admission: &RegisteredReadAdmission<'_>,
        database_path: &Path,
    ) -> Result<Self, S3BindingError> {
        admission.recheck_registered_root()?;
        validate_appdata_location(admission, database_path)?;
        let connection = Connection::open_with_flags(
            database_path,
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
            return Err(S3BindingError::UnsupportedSchema(version));
        }
        admission.recheck_registered_root()?;
        Ok(Self { connection, database_path: database_path.to_path_buf() })
    }

    /// A trusted host calls this only after separately checking the existing
    /// S3 head and obtaining user approval to join that exact remote namespace.
    /// Re-binding an established workspace or stealing another local
    /// workspace's remote scope fails without changing the existing record.
    ///
    /// The current SDK-level S3Head is a transport integrity proof; it is
    /// neither a publisher signature nor an anti-rollback guarantee.
    pub(crate) fn bind_existing_verified_s3(
        &mut self,
        admission: &RegisteredReadAdmission<'_>,
        profile_id: &str,
        profile: &S3ConnectionProfile,
        keyspace: &S3Keyspace,
        verified: &S3VerifiedHead,
    ) -> Result<RegisteredS3Binding, S3BindingError> {
        admission.recheck_registered_root()?;
        validate_appdata_location(admission, &self.database_path)?;
        binding_validation::validate_profile(profile_id, profile, verified)?;
        binding_validation::validate_existing_head(keyspace, verified)?;

        let (device, file) = admission.registered_root_identity_for_profile()?;
        let proposal = RegisteredS3Binding {
            workspace_id: admission.registered_workspace_id(),
            local_root_path: admission.registered_root_path().to_str()
                .ok_or(S3BindingError::InvalidStoreLocation)?.to_owned(),
            local_root_device: device,
            local_root_file: file,
            profile_id: profile_id.to_owned(),
            vault_id: keyspace.vault_id(),
            bucket: profile.bucket.clone(),
            region: profile.region.clone(),
            endpoint: profile.endpoint.clone(),
            force_path_style: profile.force_path_style,
            remote_head_key: keyspace.current_head_key(),
        };
        let scope_hash = proposal.scope_hash()?;
        let record_json = serde_json::to_vec(&proposal)
            .map_err(|_| S3BindingError::CorruptedBinding)?;
        let digest = blake3::hash(&record_json).to_hex().to_string();

        let tx = self.connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
        if let Some(previous) = load(&tx, proposal.workspace_id)? {
            if previous != proposal { return Err(S3BindingError::BindingConflict); }
            tx.commit()?;
            admission.recheck_registered_root()?;
            return Ok(previous);
        }
        binding_validation::insert_binding(&tx, &proposal, profile_id, &scope_hash, &record_json, &digest)?;
        tx.commit()?;
        // A root change after commit creates an ambiguous but retained config,
        // not permission to continue. Never unlink or silently rebind it.
        admission.recheck_registered_root()?;
        Ok(proposal)
    }

    /// On subsequent Core launches use a newly opened registered admission;
    /// the original local file identity and registration must still match.
    pub(crate) fn load_for_registered(
        &self,
        admission: &RegisteredReadAdmission<'_>,
    ) -> Result<Option<RegisteredS3Binding>, S3BindingError> {
        admission.recheck_registered_root()?;
        validate_appdata_location(admission, &self.database_path)?;
        let binding = load(&self.connection, admission.registered_workspace_id())?;
        if let Some(ref binding) = binding {
            let (device, file) = admission.registered_root_identity_for_profile()?;
            if binding.local_root_device != device
                || binding.local_root_file != file
                || binding.local_root_path
                    != admission.registered_root_path().to_str()
                        .ok_or(S3BindingError::InvalidStoreLocation)?
            {
                return Err(S3BindingError::BindingConflict);
            }
        }
        admission.recheck_registered_root()?;
        Ok(binding)
    }
}

fn load(
    connection: &Connection,
    workspace_id: Uuid,
) -> Result<Option<RegisteredS3Binding>, S3BindingError> {
    let row: Option<(String, String, Vec<u8>, String)> = connection.query_row(
        "SELECT profile_id, remote_scope_hash, record_json, record_hash
         FROM registered_s3_bindings WHERE workspace_id = ?1",
        [workspace_id.to_string()],
        |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
    ).optional()?;
    let Some((profile_id, scope_hash, json, digest)) = row else { return Ok(None); };
    if blake3::hash(&json).to_hex().as_str() != digest {
        return Err(S3BindingError::CorruptedBinding);
    }
    let binding: RegisteredS3Binding = serde_json::from_slice(&json)
        .map_err(|_| S3BindingError::CorruptedBinding)?;
    if binding.workspace_id != workspace_id
        || binding.profile_id != profile_id
        || binding.scope_hash()? != scope_hash
    {
        return Err(S3BindingError::CorruptedBinding);
    }
    Ok(Some(binding))
}

// Reuse the same canonical-root/reparse/hardlink checks for a separate
// private V2 observation journal. Do not put trust receipts in user vaults.
pub(super) fn validate_appdata_location(
    admission: &RegisteredReadAdmission<'_>,
    database_path: &Path,
) -> Result<(), S3BindingError> {
    appdata_location::validate(admission, database_path)
}

#[cfg(test)]
mod tests {
    include!("profile_binding_tests.rs");
}
