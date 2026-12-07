//! SHIVA-C3: durable projection visibility / epoch fence (non-shipping).
//!
//! No original text, path, plugin authority, worker or index is stored here.
//! Trusted host-only callers must bind a real registered root and pinned file,
//! obtain consent, verify worker frames and index commit separately. The
//! ledger is a derived-data visibility authority, not a replacement File Gate.
//! All cooperating revocations, publications and synchronous delivery must
//! use this SAME database. An unrelated broker or filesystem writer is not
//! fenced. The app-data directory, database/sidecar ACLs, OS custody, installed
//! build and wiring to actual search remain release gates. Never run callbacks
//! from a guest, worker, remote request, or return an unguarded candidate.
//! No default search, schema migration, or UI integration.

#![allow(dead_code)] // Standalone opt-in contract until the host adapter exists.

use rusqlite::{params, Connection, OpenFlags, OptionalExtension, Transaction, TransactionBehavior};
use std::fs::{self, OpenOptions};
use std::path::Path;
use std::time::Duration;
use uuid::Uuid;

const SCHEMA: i64 = 1;

#[derive(Debug)]
pub(crate) enum VisibilityError {
    Sql(rusqlite::Error),
    Io(std::io::Error),
    Invalid,
    Denied,
    EpochExhausted,
}
impl From<rusqlite::Error> for VisibilityError {
    fn from(error: rusqlite::Error) -> Self { Self::Sql(error) }
}
impl From<std::io::Error> for VisibilityError {
    fn from(error: std::io::Error) -> Self { Self::Io(error) }
}
type Result<T> = std::result::Result<T, VisibilityError>;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct SourceKey {
    pub workspace: Uuid,
    pub document: Uuid,
}

/// Opaque revision fingerprint covering source custody and extraction version.
/// The caller is responsible for authenticating these inputs, not the hash.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct Revision([u8; 32]);
impl Revision {
    pub(crate) fn from_host_observation(
        root: (u64, u64),
        file: (u64, u64),
        source_hash: [u8; 32],
        protocol: u32,
        format: &str,
        extractor: &str,
    ) -> Result<Self> {
        if root.1 == 0 || file.1 == 0 || protocol == 0
            || format.is_empty() || format.len() > 32
            || extractor.is_empty() || extractor.len() > 128 {
            return Err(VisibilityError::Invalid);
        }
        let mut hash = blake3::Hasher::new();
        hash.update(b"akula-shiva-projection-revision-v1\0");
        for value in [root.0, root.1, file.0, file.1] {
            hash.update(&value.to_le_bytes());
        }
        hash.update(&source_hash);
        hash.update(&protocol.to_le_bytes());
        for value in [format, extractor] {
            hash.update(&(value.len() as u32).to_le_bytes());
            hash.update(value.as_bytes());
        }
        Ok(Self(*hash.finalize().as_bytes()))
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct Lease {
    key: SourceKey,
    epoch: i64,
    revision: Revision,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct Candidate {
    lease: Lease,
    generation: i64,
}
impl Candidate {
    pub(crate) fn generation(self) -> i64 { self.generation }
}

pub(crate) struct ProjectionVisibility {
    db: Connection,
}
fn keys(key: SourceKey) -> (String, String) {
    (key.workspace.to_string(), key.document.to_string())
}
fn configure(db: &Connection) -> Result<()> {
    db.busy_timeout(Duration::from_secs(2))?;
    db.execute_batch("PRAGMA foreign_keys=ON; PRAGMA synchronous=FULL;")?;
    Ok(())
}

impl ProjectionVisibility {
    /// Explicit provisioning into trusted private host app-data only. Never
    /// recreate a missing ledger from a search/read path.
    pub(crate) fn provision_new(path: &Path) -> Result<Self> {
        let mut options = OpenOptions::new();
        options.write(true).create_new(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.mode(0o600);
        }
        drop(options.open(path)?);
        let db = Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_WRITE)?;
        configure(&db)?;
        db.execute_batch(
            "BEGIN IMMEDIATE;
             CREATE TABLE authority (
               workspace TEXT NOT NULL, document TEXT NOT NULL,
               epoch INTEGER NOT NULL CHECK(epoch>0),
               revision BLOB NOT NULL CHECK(length(revision)=32),
               allowed INTEGER NOT NULL CHECK(allowed IN(0,1)),
               active INTEGER,
               PRIMARY KEY(workspace, document)
             );
             CREATE TABLE intent (
               generation INTEGER PRIMARY KEY AUTOINCREMENT,
               workspace TEXT NOT NULL, document TEXT NOT NULL,
               epoch INTEGER NOT NULL, revision BLOB NOT NULL CHECK(length(revision)=32),
               FOREIGN KEY(workspace,document) REFERENCES authority(workspace,document)
             );
             PRAGMA user_version=1;
             COMMIT;"
        )?;
        Ok(Self { db })
    }

    pub(crate) fn open_existing(path: &Path) -> Result<Self> {
        let meta = fs::symlink_metadata(path)?;
        if !meta.is_file() || meta.file_type().is_symlink() {
            return Err(VisibilityError::Invalid);
        }
        #[cfg(windows)]
        {
            use std::os::windows::fs::MetadataExt;
            if meta.file_attributes() & 0x400 != 0 { return Err(VisibilityError::Invalid); }
        }
        let db = Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_WRITE)?;
        configure(&db)?;
        let version: i64 = db.query_row("PRAGMA user_version", [], |row| row.get(0))?;
        let integrity: String = db.query_row("PRAGMA quick_check(1)", [], |row| row.get(0))?;
        if version != SCHEMA || integrity != "ok" {
            return Err(VisibilityError::Invalid);
        }
        // Check the expected schema, not just a user_version number.
        db.prepare("SELECT workspace,document,epoch,revision,allowed,active FROM authority LIMIT 0")?;
        db.prepare("SELECT generation,workspace,document,epoch,revision FROM intent LIMIT 0")?;
        Ok(Self { db })
    }

    /// Explicit trusted host consent/revision change. Always advances the
    /// epoch, including a regrant of identical bytes; old leases stay stale.
    pub(crate) fn authorize_revision_for_host(
        &mut self, key: SourceKey, revision: Revision,
    ) -> Result<Lease> {
        if key.workspace.is_nil() || key.document.is_nil() {
            return Err(VisibilityError::Invalid);
        }
        let (w, d) = keys(key);
        let tx = self.db.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let n = tx.execute(
            "INSERT INTO authority(workspace,document,epoch,revision,allowed,active)
             VALUES(?1,?2,1,?3,1,NULL)
             ON CONFLICT(workspace,document) DO UPDATE SET
               epoch=authority.epoch+1, revision=excluded.revision,allowed=1,active=NULL
             WHERE authority.epoch < ?4",
            params![w, d, &revision.0[..], i64::MAX],
        )?;
        if n != 1 {
            // Saturation is terminal for this registration: a failed
            // revision transition must not leave the old projection active.
            tx.execute(
                "UPDATE authority SET allowed=0,active=NULL WHERE workspace=?1 AND document=?2",
                params![w, d],
            )?;
            tx.commit()?;
            return Err(VisibilityError::EpochExhausted);
        }
        let epoch = tx.query_row(
            "SELECT epoch FROM authority WHERE workspace=?1 AND document=?2",
            params![w, d], |row| row.get(0),
        )?;
        tx.commit()?;
        Ok(Lease { key, epoch, revision })
    }

    /// Serialized with activation and synchronous delivery. Denial is durable
    /// before this operation returns success. No physical index erasure claim.
    pub(crate) fn revoke_for_host(&mut self, key: SourceKey) -> Result<()> {
        let (w, d) = keys(key);
        let tx = self.db.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let n = tx.execute(
            "UPDATE authority SET epoch=CASE WHEN epoch<?3 THEN epoch+1 ELSE epoch END,
             allowed=0,active=NULL WHERE workspace=?1 AND document=?2",
            params![w, d, i64::MAX],
        )?;
        if n != 1 { return Err(VisibilityError::Denied); }
        tx.commit()?;
        Ok(())
    }

    /// Durable generation intent after separately verified worker output.
    /// No IndexWriter access and no content is admitted by this function.
    pub(crate) fn stage_verified(&mut self, lease: Lease) -> Result<Candidate> {
        let (w, d) = keys(lease.key);
        let tx = self.db.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let n = tx.execute(
            "INSERT INTO intent(workspace,document,epoch,revision)
             SELECT workspace,document,epoch,revision FROM authority
             WHERE workspace=?1 AND document=?2 AND epoch=?3 AND revision=?4 AND allowed=1",
            params![w, d, lease.epoch, &lease.revision.0[..]],
        )?;
        if n != 1 { return Err(VisibilityError::Denied); }
        let generation = tx.last_insert_rowid();
        tx.commit()?;
        Ok(Candidate { lease, generation })
    }

    /// Caller supplies a *trusted* exact-generation index readback after
    /// Tantivy commit. Never treat a worker End frame as that witness.
    pub(crate) fn activate_after_index(
        &mut self, candidate: Candidate, index_has_generation: impl FnOnce(i64) -> bool,
    ) -> Result<bool> {
        let tx = self.db.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let Some(active) = current_intent(&tx, candidate)? else { return Ok(false); };
        if active.is_some_and(|g| g > candidate.generation)
            || !index_has_generation(candidate.generation) {
            return Ok(false);
        }
        let (w, d) = keys(candidate.lease.key);
        let n = tx.execute(
            "UPDATE authority SET active=?3 WHERE workspace=?1 AND document=?2",
            params![w, d, candidate.generation],
        )?;
        if n != 1 { return Err(VisibilityError::Denied); }
        tx.commit()?;
        Ok(true)
    }

    /// The sink must finish synchronous trusted delivery inside this fence.
    /// Do not queue/return content for later use, re-enter this ledger or run
    /// untrusted code while locked. A competing revocation either commits
    /// first (no sink call), or waits until this delivery finishes. If commit
    /// fails after the sink ran, already-delivered data cannot be recalled.
    /// No claim about filesystem/permission changes outside this ledger.
    pub(crate) fn deliver_if_current(
        &mut self, candidate: Candidate, sink: impl FnOnce(),
    ) -> Result<bool> {
        let tx = self.db.transaction_with_behavior(TransactionBehavior::Immediate)?;
        if current_intent(&tx, candidate)? != Some(Some(candidate.generation)) {
            return Ok(false);
        }
        sink();
        tx.commit()?;
        Ok(true)
    }

    /// Exclusive startup recovery (no live extraction jobs): discard inactive intents only.
    /// Existing stale Tantivy candidates must still pass the ledger gate.
    pub(crate) fn recover_inactive(&mut self) -> Result<usize> {
        let tx = self.db.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let removed = tx.execute(
            "DELETE FROM intent WHERE NOT EXISTS (
               SELECT 1 FROM authority a WHERE a.workspace=intent.workspace
               AND a.document=intent.document AND a.allowed=1 AND a.active=intent.generation
               AND a.epoch=intent.epoch AND a.revision=intent.revision)",
            [],
        )?;
        tx.commit()?;
        Ok(removed)
    }
}

/// Outer None: stale/missing/forged intent. Inner None: valid but inactive.
fn current_intent(tx: &Transaction<'_>, candidate: Candidate) -> Result<Option<Option<i64>>> {
    let (w, d) = keys(candidate.lease.key);
    Ok(tx.query_row(
        "SELECT a.active FROM authority a JOIN intent i
           ON i.workspace=a.workspace AND i.document=a.document
         WHERE a.workspace=?1 AND a.document=?2 AND a.allowed=1
           AND a.epoch=?3 AND a.revision=?4 AND i.epoch=a.epoch
           AND i.revision=a.revision AND i.generation=?5",
        params![w, d, candidate.lease.epoch, &candidate.lease.revision.0[..], candidate.generation],
        |row| row.get(0),
    ).optional()?)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;

    fn key() -> SourceKey {
        SourceKey { workspace: Uuid::new_v4(), document: Uuid::new_v4() }
    }
    fn revision(file: u64, bytes: &[u8]) -> Revision {
        Revision::from_host_observation(
            (1, 2), (1, file), *blake3::hash(bytes).as_bytes(), 1, "txt", "shiva-worker/0.1.0",
        ).unwrap()
    }
    fn fixture() -> (tempfile::TempDir, ProjectionVisibility) {
        let dir = tempfile::tempdir().unwrap();
        let db = ProjectionVisibility::provision_new(&dir.path().join("visibility.sqlite")).unwrap();
        (dir, db)
    }
    fn active(db: &mut ProjectionVisibility, key: SourceKey, rev: Revision) -> (Lease, Candidate) {
        let lease = db.authorize_revision_for_host(key, rev).unwrap();
        let c = db.stage_verified(lease).unwrap();
        assert!(db.activate_after_index(c, |g| g == c.generation()).unwrap());
        (lease, c)
    }

    #[test]
    fn intent_never_delivers_without_exact_index_readback_and_activation() {
        let (_dir, mut db) = fixture();
        let lease = db.authorize_revision_for_host(key(), revision(3, b"source")).unwrap();
        let c = db.stage_verified(lease).unwrap();
        assert!(!db.deliver_if_current(c, || panic!("inactive leaked")).unwrap());
        assert!(!db.activate_after_index(c, |_| false).unwrap());
        assert!(!db.deliver_if_current(c, || panic!("unverified leaked")).unwrap());
        assert!(db.activate_after_index(c, |g| g == c.generation()).unwrap());
        let called = Cell::new(0);
        assert!(db.deliver_if_current(c, || called.set(called.get()+1)).unwrap());
        assert_eq!(called.get(), 1);
    }

    #[test]
    fn revoke_and_identical_regrant_deny_previous_lease_and_generation() {
        let (_dir, mut db) = fixture();
        let id = key();
        let rev = revision(3, b"source");
        let (lease, c) = active(&mut db, id, rev);
        db.revoke_for_host(id).unwrap();
        assert!(!db.deliver_if_current(c, || panic!("revoked leaked")).unwrap());
        let fresh = db.authorize_revision_for_host(id, rev).unwrap();
        assert!(fresh.epoch > lease.epoch);
        assert!(matches!(db.stage_verified(lease), Err(VisibilityError::Denied)));
        assert!(!db.activate_after_index(c, |_| panic!("old witness called")).unwrap());
        assert!(!db.deliver_if_current(c, || panic!("regranted old data")).unwrap());
    }

    #[test]
    fn independent_connections_serialize_delivery_and_revoke() {
        let (dir, mut db) = fixture();
        let id = key();
        let (_, c) = active(&mut db, id, revision(3, b"source"));
        let mut revoker = ProjectionVisibility::open_existing(&dir.path().join("visibility.sqlite")).unwrap();
        revoker.db.busy_timeout(Duration::ZERO).unwrap();
        assert!(db.deliver_if_current(c, || {
            // The separate SQLite connection cannot commit a revoke while
            // the trusted synchronous delivery transaction is holding its fence.
            let error = revoker.revoke_for_host(id).unwrap_err();
            assert!(matches!(error, VisibilityError::Sql(rusqlite::Error::SqliteFailure(e, _))
                if matches!(e.code, rusqlite::ErrorCode::DatabaseBusy | rusqlite::ErrorCode::DatabaseLocked)));
        }).unwrap());
        revoker.revoke_for_host(id).unwrap();
        assert!(!db.deliver_if_current(c, || panic!("post-revoke leaked")).unwrap());
    }

    #[test]
    fn source_identity_and_revision_are_bound_not_just_path_or_byte_count() {
        let (_dir, mut db) = fixture();
        let id = key();
        let first = revision(3, b"old");
        let (_, c) = active(&mut db, id, first);
        assert_ne!(first, revision(4, b"old"));
        assert_ne!(first, revision(3, b"new"));
        let next = db.authorize_revision_for_host(id, revision(4, b"old")).unwrap();
        assert!(!db.deliver_if_current(c, || panic!("old identity leaked")).unwrap());
        let newer = db.stage_verified(next).unwrap();
        let forged = Candidate { lease: next, generation: c.generation() };
        assert!(!db.activate_after_index(forged, |_| panic!("forged witness called")).unwrap());
        assert!(db.activate_after_index(newer, |_| true).unwrap());
    }

    #[test]
    fn restart_preserves_active_and_discards_pending_without_resurrection() {
        let (dir, mut db) = fixture();
        let id = key();
        let (lease, c) = active(&mut db, id, revision(3, b"source"));
        let pending = db.stage_verified(lease).unwrap();
        drop(db);
        let mut db = ProjectionVisibility::open_existing(&dir.path().join("visibility.sqlite")).unwrap();
        assert_eq!(db.recover_inactive().unwrap(), 1);
        assert!(db.deliver_if_current(c, || {}).unwrap());
        assert!(!db.activate_after_index(pending, |_| panic!("removed intent")).unwrap());
        let newer = db.stage_verified(lease).unwrap();
        assert!(newer.generation() > pending.generation());
        assert!(db.activate_after_index(newer, |_| true).unwrap());
        assert!(!db.activate_after_index(c, |_| panic!("older generation")).unwrap());
        assert!(!db.deliver_if_current(c, || panic!("older active leaked")).unwrap());
    }

    #[test]
    fn epoch_saturation_never_preserves_or_regrants_an_active_projection() {
        let (_dir, mut db) = fixture();
        let id = key();
        let rev = revision(3, b"source");
        let (w, d) = keys(id);
        db.authorize_revision_for_host(id, rev).unwrap();
        db.db.execute(
            "UPDATE authority SET epoch=?3 WHERE workspace=?1 AND document=?2",
            params![w, d, i64::MAX - 1],
        ).unwrap();
        let (lease, c) = active(&mut db, id, rev);
        assert_eq!(lease.epoch, i64::MAX);
        assert!(matches!(db.authorize_revision_for_host(id, rev), Err(VisibilityError::EpochExhausted)));
        assert!(!db.deliver_if_current(c, || panic!("saturated revision leaked")).unwrap());
        db.revoke_for_host(id).unwrap();
        assert!(matches!(db.stage_verified(lease), Err(VisibilityError::Denied)));
        assert!(matches!(db.authorize_revision_for_host(id, rev), Err(VisibilityError::EpochExhausted)));
        assert!(!db.activate_after_index(c, |_| panic!("saturated lease activated")).unwrap());
    }

    #[test]
    fn missing_ledger_never_recreates_and_other_sources_are_isolated() {
        let (dir, mut db) = fixture();
        let missing = dir.path().join("missing.sqlite");
        assert!(ProjectionVisibility::open_existing(&missing).is_err());
        assert!(!missing.exists());
        let a = key();
        let b = SourceKey { workspace: Uuid::new_v4(), document: a.document };
        let (_, first) = active(&mut db, a, revision(3, b"source"));
        let (_, second) = active(&mut db, b, revision(3, b"source"));
        db.revoke_for_host(a).unwrap();
        assert!(!db.deliver_if_current(first, || panic!("first leaked")).unwrap());
        assert!(db.deliver_if_current(second, || {}).unwrap());
    }
}
