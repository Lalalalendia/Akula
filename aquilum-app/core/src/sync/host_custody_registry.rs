//! SYNC-P0-A: installer-owned shared custody registry, independent of appdata.
//!
//! The normal Core File Gate and HistoryService do NOT consult this yet. This
//! module deliberately provides only fail-closed durable *registration
//! evidence*. It cannot authorize a write, clear HOLD, grant S3 CAS, or make
//! same-user hostile processes trustworthy. The next P0-B must carry one
//! verified host source into EVERY cooperative Core/HistoryService admission
//! and hold an external OS epoch through primary bytes plus history.
//!
//! A Core must never create this database on a missing-file read. The host
//! installer explicitly provisions it once at a stable, trusted path outside
//! all vaults and every private appdata. A missing, damaged or unexpected
//! schema is an error, not an empty enrollment roster.

use super::VaultId;
use super::host_ledger_identity::{HostLedgerIdentity, HostLedgerObjectIds};
use rusqlite::{params, Connection, OpenFlags, TransactionBehavior};
use serde::{Deserialize, Serialize};
use std::fs::{self, OpenOptions};
use std::path::Path;
#[cfg(unix)]
use std::os::unix::fs::PermissionsExt;

const SCHEMA_VERSION: i64 = 1;
const MAX_RECORD_BYTES: usize = 4096;
const MAX_HOST_RECORDS: usize = 1024;

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct PhysicalObjectId {
    pub device: u64,
    pub file: u64,
}

impl PhysicalObjectId {
    fn valid(self) -> bool { self.file != 0 }
    fn key(self) -> String { format!("{:016x}:{:016x}", self.device, self.file) }
}

/// All identifiers must come from independently pinned host read/OS-lock
/// admissions, never from arbitrary JSON supplied by an S3 server.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct HostCustodyRecord {
    pub root_path: String,
    pub root_identity: PhysicalObjectId,
    pub vault_id: VaultId,
    pub profile_id: String,
    pub custody_scope_path: String,
    pub lock_identity: PhysicalObjectId,
}

impl HostCustodyRecord {
    fn strict_validate(&self) -> bool {
        !self.root_path.is_empty()
            && self.root_path.len() <= 2048
            && Path::new(&self.root_path).is_absolute()
            && self.root_identity.valid()
            && self.lock_identity.valid()
            && !self.custody_scope_path.is_empty()
            && self.custody_scope_path.len() <= 2048
            && Path::new(&self.custody_scope_path).is_absolute()
            && !Path::new(&self.custody_scope_path).starts_with(&self.root_path)
            && self.profile_id.len() <= 96
            && !self.profile_id.is_empty()
            && self.profile_id.bytes().all(|c| c.is_ascii_lowercase()
                || c.is_ascii_digit() || c == b'-' || c == b'_')
    }
}

#[allow(dead_code)]
#[derive(Debug)]
pub(crate) enum HostCustodyError {
    Io(std::io::Error),
    Sqlite(rusqlite::Error),
    InvalidHostLocation,
    UnsupportedSchema,
    DamagedRegistry,
    InvalidRecord,
    ConflictingEnrollment,
}

impl From<std::io::Error> for HostCustodyError {
    fn from(e: std::io::Error) -> Self { Self::Io(e) }
}
impl From<rusqlite::Error> for HostCustodyError {
    fn from(e: rusqlite::Error) -> Self { Self::Sqlite(e) }
}

#[allow(dead_code)]
pub(crate) struct SharedHostCustodyRegistry {
    conn: Connection,
    /// Pinned DB name+parent; detects namespace switches, not hostile ACL bypass.
    identity: HostLedgerIdentity,
}

#[allow(dead_code)]
// Preliminary namespace rejection only. This guards the *immediate*
// host-ledger parent against a symlink/junction substitution, but does NOT
// pin ancestor directories, inode identity, owner/ACL or SQLite WAL/SHM.
fn checked_host_parent(path: &Path) -> Result<&Path, HostCustodyError> {
    let parent = path.parent().ok_or(HostCustodyError::InvalidHostLocation)?;
    let entry = fs::symlink_metadata(parent)?;
    if !entry.is_dir() || entry.file_type().is_symlink() {
        return Err(HostCustodyError::InvalidHostLocation);
    }
    #[cfg(windows)]
    if {
        use std::os::windows::fs::MetadataExt;
        entry.file_attributes() & 0x0000_0400 != 0
    } {
        // Windows directory reparse points (including junctions) cannot
        // redirect a compiler-pinned host ledger to a private empty DB.
        return Err(HostCustodyError::InvalidHostLocation);
    }
    Ok(parent)
}

impl SharedHostCustodyRegistry {
    /// INSTALLER ONLY. Provision in a *pre-existing*, non-symlink host
    /// directory, and explicitly prohibit creating it in any local workspace
    /// or appdata. Never replace an existing file, including a torn database.
    /// The installer must additionally enforce its platform ACL/owner policy;
    /// this API alone is not a privileged trust root.
    pub(crate) fn provision_new(
        path: &Path, forbidden_roots: &[&Path],
    ) -> Result<Self, HostCustodyError> {
        let parent = fs::canonicalize(checked_host_parent(path)?)?;
        for forbidden in forbidden_roots {
            let other = fs::canonicalize(forbidden)?;
            if parent.starts_with(other) {
                return Err(HostCustodyError::InvalidHostLocation);
            }
        }
        // create_new means a failed/interrupted install cannot erase a
        // previous, potentially valid registration or silently start anew.
        let file = OpenOptions::new().write(true).create_new(true).open(path)?;
        #[cfg(unix)]
        file.set_permissions(fs::Permissions::from_mode(0o600))?;
        drop(file);
        let identity = HostLedgerIdentity::capture(path)?;
        let conn = Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_WRITE)?;
        configure(&conn)?;
        conn.execute_batch(
            "BEGIN IMMEDIATE;
             CREATE TABLE shared_custody (
                 root_key TEXT PRIMARY KEY NOT NULL,
                 root_path TEXT NOT NULL UNIQUE,
                 record_json BLOB NOT NULL,
                 record_blake3 TEXT NOT NULL
             );
             PRAGMA user_version = 1;
             COMMIT;",
        )?;
        identity.recheck()?;
        Ok(Self { conn, identity })
    }

    /// Ordinary Core must use this method: NEVER open with CREATE, auto
    /// migrate, automatically clear corruption, or infer an empty registry
    /// from a missing shared host database.
    pub(crate) fn open_existing(path: &Path) -> Result<Self, HostCustodyError> {
        Self::open_existing_checked(path, None)
    }

    /// Lower-level primitive for future installer integration, NOT an
    /// authorization API: 'expected' must come from an OS-protected, independent
    /// trust anchor. The ordinary Core deliberately does not call this yet.
    #[allow(dead_code)]
    pub(super) fn open_existing_with_expected(
        path: &Path,
        expected: HostLedgerObjectIds,
    ) -> Result<Self, HostCustodyError> {
        Self::open_existing_checked(path, Some(expected))
    }

    /// Dedicated compiler-selected installer-witness route. Only the
    /// approved, independent witness reader may supply expected physical IDs.
    /// This does not authenticate ownership without a real OS-protected
    /// installer authority over the witness and its directory.
    #[cfg(feature = "sync-installed-host-witness")]
    pub(crate) fn open_existing_installer_witness(
        path: &Path, witness_path: &Path,
    ) -> Result<Self, HostCustodyError> {
        let expected = super::host_install_witness::read_installer_witness(
            path, witness_path,
        )?;
        Self::open_existing_checked(path, Some(expected))
    }

    fn open_existing_checked(
        path: &Path,
        expected: Option<HostLedgerObjectIds>,
    ) -> Result<Self, HostCustodyError> {
        // Never follow a substituted parent alias into another, freshly
        // provisioned but empty registry. Missing/untrusted path stays HOLD.
        checked_host_parent(path)?;
        let entry = fs::symlink_metadata(path)?;
        if !entry.is_file() || entry.file_type().is_symlink() {
            return Err(HostCustodyError::InvalidHostLocation);
        }
        let identity = HostLedgerIdentity::capture(path)?;
        // Fail before SQLite opens a write-capable handle if a true external
        // installer witness identifies a DIFFERENT physical host namespace.
        if let Some(expected) = expected {
            identity.require_expected(expected)?;
        }
        let conn = Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_WRITE)?;
        configure(&conn)?;
        validate_open_registry(&conn)?;
        identity.recheck()?;
        if let Some(expected) = expected {
            identity.require_expected(expected)?;
        }
        Ok(Self { conn, identity })
    }

    /// Insert-only registration by physically identified root, with
    /// immutable VaultId/profile and exact OS lock object. Reopening or
    /// retrying the exact same record is idempotent. The SQLite transaction
    /// is WAL/FULL; missing ACK must be followed by readback, never replace.
    pub(crate) fn enroll(
        &mut self, record: &HostCustodyRecord,
    ) -> Result<(), HostCustodyError> {
        if !record.strict_validate() {
            return Err(HostCustodyError::InvalidRecord);
        }
        let bytes = serde_json::to_vec(record)
            .map_err(|_| HostCustodyError::InvalidRecord)?;
        if bytes.len() > MAX_RECORD_BYTES {
            return Err(HostCustodyError::InvalidRecord);
        }
        self.identity.recheck()?;
        let key = record.root_identity.key();
        let digest = blake3::hash(&bytes).to_hex().to_string();
        let tx = self.conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let sidecars = self.identity.sidecars()?;
        self.identity.recheck()?;
        let existing = lookup(&tx, &key, &record.root_path)?;
        if let Some(previous) = existing {
            if previous != *record {
                return Err(HostCustodyError::ConflictingEnrollment);
            }
            require_same_registry_sidecars(&self.identity, sidecars)?;
            tx.commit()?;
            self.identity.recheck()?;
            return Ok(());
        }
        // The same physical host registry must not register a parent and a
        // nested workspace as independently authorized S3 participants.
        // Check INSIDE the same BEGIN IMMEDIATE used by ordinary writers:
        // alternate appdata and different inode identities cannot race in
        // a conflicting hierarchy after both received positive enrollment.
        if has_registered_path_overlap(&tx, Path::new(&record.root_path))? {
            return Err(HostCustodyError::ConflictingEnrollment);
        }
        tx.execute(
            "INSERT INTO shared_custody(root_key, root_path, record_json, record_blake3)
             VALUES (?1, ?2, ?3, ?4)",
            params![key, record.root_path, bytes, digest],
        )?;
        require_same_registry_sidecars(&self.identity, sidecars)?;
        tx.commit()?;
        self.identity.recheck()?;
        Ok(())
    }

    /// A cooperating host-configured admission epoch, NOT write permission.
    /// BEGIN IMMEDIATE takes the SAME host-wide SQLite writer lock as enroll.
    /// The caller must retain this lease over primary bytes AND HistoryService
    /// and separately enforce physical root pinning and all File Gate policy.
    /// Normal Core does not use this yet; PR #251 remains release-blocking.
    pub(crate) fn with_unenrolled_epoch<T>(
        &mut self,
        root_path: &Path,
        root_identity: PhysicalObjectId,
        operation: impl FnOnce() -> T,
    ) -> Result<T, HostCustodyError> {
        if !root_identity.valid() {
            return Err(HostCustodyError::InvalidRecord);
        }
        self.identity.recheck()?;
        let root = normalized_root_for_lookup(root_path)?;
        let transaction =
            self.conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let sidecars = self.identity.sidecars()?;
        self.identity.recheck()?;
        // Enrollment cannot commit between lookup and the full publication.
        if lookup(&transaction, &root_identity.key(), &root)?.is_some() {
            return Err(HostCustodyError::ConflictingEnrollment);
        }
        // The exact same, component-boundary overlap invariant must be used
        // by BOTH enrollment and ordinary File Gate publication.
        if has_registered_path_overlap(&transaction, Path::new(&root))? {
            return Err(HostCustodyError::ConflictingEnrollment);
        }
        let outcome = operation();
        // Fail closed if the shared host ledger or WAL/SHM name changed while
        // the primary note and HistoryService were in flight. The caller must
        // treat an error after operation() as ambiguous/NeedsReview, not retry.
        require_same_registry_sidecars(&self.identity, sidecars)?;
        transaction.commit()?;
        require_same_registry_sidecars(&self.identity, sidecars)?;
        Ok(outcome)
    }

    /// A checked read only. A missing record is never write authorization.
    pub(crate) fn inspect(
        &self, root_path: &Path, root_identity: PhysicalObjectId,
    ) -> Result<Option<HostCustodyRecord>, HostCustodyError> {
        if !root_identity.valid() {
            return Err(HostCustodyError::InvalidRecord);
        }
        self.identity.recheck()?;
        let root = normalized_root_for_lookup(root_path)?;
        let found = lookup(&self.conn, &root_identity.key(), &root)?;
        if let Some(ref record) = found {
            if record.root_path != root || record.root_identity != root_identity {
                return Err(HostCustodyError::ConflictingEnrollment);
            }
        }
        self.identity.recheck()?;
        Ok(found)
    }
}

fn normalized_root_for_lookup(root_path: &Path) -> Result<String, HostCustodyError> {
    // Refuse symlink/junction leaves; a full production admission must also
    // pin trusted host directory and ancestry handles.
    let selected = fs::symlink_metadata(root_path)?;
    if !selected.is_dir() || selected.file_type().is_symlink() {
        return Err(HostCustodyError::InvalidRecord);
    }
    #[cfg(windows)]
    if {
        use std::os::windows::fs::MetadataExt;
        selected.file_attributes() & 0x0000_0400 != 0
    } {
        return Err(HostCustodyError::InvalidRecord);
    }
    // macOS /var and /private/var, and Windows extended path spellings,
    // must never become alternate, falsely-unregistered lookup keys.
    let physical_path = fs::canonicalize(root_path)?;
    Ok(physical_path.to_str()
        .ok_or(HostCustodyError::InvalidRecord)?.to_owned())
}

fn configure(conn: &Connection) -> Result<(), HostCustodyError> {
    conn.execute_batch(
        "PRAGMA journal_mode = WAL;
         PRAGMA synchronous = FULL;
         PRAGMA busy_timeout = 5000;
         PRAGMA foreign_keys = ON;",
    )?;
    Ok(())
}

/// Canonical host roots may have distinct device:file identities while
/// overlapping as parent/child paths. Consult every registered root inside
/// the caller's BEGIN IMMEDIATE transaction; never infer authority from an
/// exact-only UUID or inode lookup. strip_root compares whole path components
/// and normalizes Windows case/extended prefixes and Unicode spellings.
fn has_registered_path_overlap(
    conn: &Connection,
    candidate: &Path,
) -> Result<bool, HostCustodyError> {
    let mut statement = conn.prepare("SELECT root_path FROM shared_custody")?;
    let entries = statement.query_map([], |row| row.get::<_, String>(0))?;
    for entry in entries {
        let existing = entry?;
        let existing = Path::new(&existing);
        if crate::search::paths::strip_root(candidate, existing).is_some()
            || crate::search::paths::strip_root(existing, candidate).is_some()
        {
            return Ok(true);
        }
    }
    Ok(false)
}

fn lookup(
    conn: &Connection, root_key: &str, root_path: &str,
) -> Result<Option<HostCustodyRecord>, HostCustodyError> {
    let mut statement = conn.prepare(
        "SELECT root_key, root_path, record_json, record_blake3
         FROM shared_custody WHERE root_key = ?1 OR root_path = ?2 LIMIT 2"
    )?;
    let mut rows = statement.query(params![root_key, root_path])?;
    let Some(row) = rows.next()? else { return Ok(None) };
    let record = decode_row(row)?;
    if rows.next()?.is_some() {
        return Err(HostCustodyError::DamagedRegistry);
    }
    Ok(Some(record))
}

/// Check both indexed columns against the complete canonical durable record.
/// BLAKE3 is accidental-corruption detection, not hostile-user authentication.
fn decode_row(row: &rusqlite::Row<'_>) -> Result<HostCustodyRecord, HostCustodyError> {
    let stored_key: String = row.get(0)?;
    let stored_path: String = row.get(1)?;
    let bytes: Vec<u8> = row.get(2)?;
    let digest: String = row.get(3)?;
    if bytes.is_empty() || bytes.len() > MAX_RECORD_BYTES
        || blake3::hash(&bytes).to_hex().as_str() != digest
    {
        return Err(HostCustodyError::DamagedRegistry);
    }
    let record: HostCustodyRecord = serde_json::from_slice(&bytes)
        .map_err(|_| HostCustodyError::DamagedRegistry)?;
    if !record.strict_validate()
        || record.root_identity.key() != stored_key
        || record.root_path != stored_path
        || serde_json::to_vec(&record).ok().as_deref() != Some(bytes.as_slice())
    {
        return Err(HostCustodyError::DamagedRegistry);
    }
    Ok(record)
}

fn validate_open_registry(conn: &Connection) -> Result<(), HostCustodyError> {
    let version: i64 = conn.query_row("PRAGMA user_version", [], |r| r.get(0))?;
    if version != SCHEMA_VERSION {
        return Err(HostCustodyError::UnsupportedSchema);
    }
    let check: String = conn.query_row("PRAGMA quick_check", [], |r| r.get(0))?;
    if check != "ok" {
        return Err(HostCustodyError::DamagedRegistry);
    }
    // Validate ALL durable rows, not just those matching a later
    // requested workspace. A corrupted root_key/path could otherwise
    // disappear from a lookup and be mistaken for "not enrolled".
    let mut count = 0usize;
    {
        let mut statement = conn.prepare(
            "SELECT root_key, root_path, record_json, record_blake3 FROM shared_custody"
        )?;
        let mut rows = statement.query([])?;
        while let Some(row) = rows.next()? {
            count += 1;
            if count > MAX_HOST_RECORDS {
                return Err(HostCustodyError::DamagedRegistry);
            }
            decode_row(row)?;
        }
    }
    Ok(())
}

fn require_same_registry_sidecars(identity: &HostLedgerIdentity, sidecars: super::host_ledger_identity::SidecarIds) -> Result<(), HostCustodyError> {
    identity.recheck()?;
    if identity.sidecars()? != sidecars {
        return Err(HostCustodyError::InvalidHostLocation);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    include!("host_custody_registry_tests.rs");
}
