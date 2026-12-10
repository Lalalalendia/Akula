//! Stage 04g-3a: fail-closed *read-only* Core host admission.
//!
//! Only Core-registered workspaces can be opened, and each preflight read
//! holds a DocumentHub reservation for its duration. A pinned directory handle
//! is compared with the live registered pathname before and after each read.
//! This is NOT a VaultPort, protective receipt, or local mutation authority:
//! no sync executor can create, replace, rename, delete or commit a baseline.

mod preimage;
mod publication_recovery;
mod staged_create;
mod verification;

use super::pinned_read::{PinnedFileIdentity, PinnedReadOnlyRoot};
use super::protection_store::{
    ProtectionOutcome, ProtectionStoreError, SqliteProtectionStore, MAX_PROTECTED_ORIGINAL_BYTES,
};
use super::OperationId;
use super::local_create::{self, UnconfirmedLocalCreate};
use super::local_recovery::{self, ReadOnlyLocalPublicationEvidence};
use super::journal::{LocalRecoveryArchivedCopy, LocalRecoveryEvidenceCase};
use super::recovery_review::{LocalRecoveryReviewEvent, LocalRecoveryReviewSnapshot,
    RecoveryReviewDisposition};
use super::{DagStoreError, JournalAction, JournalError, JournalPhase, LocalFileSnapshot,
    SqliteDagStore, SqliteSyncJournal, SyncRelativePath, VaultPortError};
use crate::app_core::Core;
use crate::documents::hub::SyncAdmissionError;
use crate::search::paths::{canonical_path, same_path};
use std::fs::{self, Metadata};
use std::path::{Path, PathBuf};
use uuid::Uuid;

/// Errors from a read-only source capture. None grants a write permission.
#[derive(Debug)]
pub(crate) enum BoundCaptureError {
    Admission(VaultPortError),
    Protection(ProtectionStoreError),
    OriginalHashMismatch,
}

impl From<VaultPortError> for BoundCaptureError {
    fn from(error: VaultPortError) -> Self { Self::Admission(error) }
}
impl From<ProtectionStoreError> for BoundCaptureError {
    fn from(error: ProtectionStoreError) -> Self { Self::Protection(error) }
}

/// No caller may commit a confirmed remote baseline using this result.
/// An error after an OS publish may leave a legitimate new file on disk:
/// recovery must inspect the target instead of retrying blind.
#[derive(Debug)]
pub(crate) enum LocalCreateError {
    Admission(VaultPortError),
    Journal(JournalError),
    Cache(DagStoreError),
    InvalidStagedIntent,
    PublicationUncertain,
}
impl From<VaultPortError> for LocalCreateError {
    fn from(error: VaultPortError) -> Self { Self::Admission(error) }
}
impl From<JournalError> for LocalCreateError {
    fn from(error: JournalError) -> Self { Self::Journal(error) }
}
impl From<DagStoreError> for LocalCreateError {
    fn from(error: DagStoreError) -> Self { Self::Cache(error) }
}

/// Read-only diagnosis can fail closed if the registered vault, journal,
/// editor admission, pinned OS handles or two observations disagree.
#[derive(Debug)]
pub(crate) enum LocalRecoveryError {
    Admission(VaultPortError),
    Journal(JournalError),
    MissingTicket,
    UnstableObservation,
}
impl From<VaultPortError> for LocalRecoveryError {
    fn from(error: VaultPortError) -> Self { Self::Admission(error) }
}
impl From<JournalError> for LocalRecoveryError {
    fn from(error: JournalError) -> Self { Self::Journal(error) }
}

/// Not externally constructible, and deliberately has no mutation methods.
#[allow(dead_code)]
pub(crate) struct RegisteredReadAdmission<'a> {
    core: &'a Core,
    root_path: PathBuf,
    workspace_id: Uuid,
    pinned: PinnedReadOnlyRoot,
    initial: RootIdentity,
}

/// Snapshot of a registered root and its observed, locked OS object.
/// The OS lock is released before this value is returned. These identities
/// are NOT durable claims, leases or write permissions.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[allow(dead_code)]
pub(crate) struct RegisteredLockObservation {
    workspace_id: Uuid,
    root_identity: (u64, u64),
    lock_identity: (u64, u64),
}

#[allow(dead_code)]
impl<'a> RegisteredReadAdmission<'a> {
    pub(crate) fn open(core: &'a Core, selected_root: &Path) -> Result<Self, VaultPortError> {
        // Do not accept an arbitrary remote manifest pathname. The trusted
        // host must first register this workspace in its local UI database.
        let selected = fs::symlink_metadata(selected_root).map_err(io)?;
        reject_reparse_root(&selected)?;
        let resolved = fs::canonicalize(selected_root).map_err(io)?;
        let root_path = canonical_path(&resolved);
        let registered = core.ui_state.list_workspaces()
            .map_err(|_| VaultPortError::PermissionDenied)?;
        let mut matches = registered.iter()
            .filter(|item| same_path(&canonical_path(Path::new(&item.path)), &root_path));
        let workspace_id = matches.next()
            .ok_or(VaultPortError::PermissionDenied)?.id;
        if matches.next().is_some() {
            // A duplicated workspace path must not allow arbitrary grant binding.
            return Err(VaultPortError::PermissionDenied);
        }

        let pinned = PinnedReadOnlyRoot::open(&root_path)?;
        let initial = pinned_identity(&pinned)?;
        if initial != named_identity(selected_root)? {
            return Err(VaultPortError::UnsafePath);
        }
        let admission = Self { core, root_path, workspace_id, pinned, initial };
        admission.check_root()?;
        Ok(admission)
    }

    /// The Core that actually established this registration. A guarded
    /// writer must never accept an unrelated Core for the same pathname.
    pub(crate) fn registered_core(&self) -> &Core {
        self.core
    }

    pub(crate) fn registered_workspace_id(&self) -> Uuid {
        self.workspace_id
    }

    /// Checked local registration identity for a configuration binding.
    /// This observation does not grant File Gate or write authority.
    pub(crate) fn registered_root_identity_for_profile(
        &self,
    ) -> Result<(u64, u64), VaultPortError> {
        self.check_root()?;
        Ok((self.initial.0, self.initial.1))
    }

    pub(crate) fn registered_root_path(&self) -> &Path {
        &self.root_path
    }

    /// Registry roots for negative app-data location checks. Read fresh from
    /// this Core, and never treat the resulting list as durable authority.
    pub(crate) fn registered_workspace_roots(&self) -> Result<Vec<PathBuf>, VaultPortError> {
        self.check_root()?;
        self.core.ui_state.workspace_roots()
            .map_err(|_| VaultPortError::PermissionDenied)
    }

    pub(crate) fn recheck_registered_root(&self) -> Result<(), VaultPortError> {
        self.check_root()
    }

    /// Registry-bound OS lock forensics ONLY. This can never permit a File
    /// Gate, HistoryService or sync write: the kernel lock is dropped when
    /// this method returns. Durable lock custody/bootstrapping is still P0.
    ///
    /// The existing lock object is required. No file, database or journal is
    /// created, unlinked, cleared, renamed or written during inspection.
    pub(crate) fn inspect_existing_filegate_lock(
        &self,
    ) -> Result<RegisteredLockObservation, VaultPortError> {
        self.check_root()?;
        let root = super::filegate_lock_probe::PinnedProbeRoot::open(&self.root_path)
            .map_err(|error| VaultPortError::Io(error.to_string()))?;
        let expected_root = (self.initial.0, self.initial.1);
        if root.identity() != expected_root {
            return Err(VaultPortError::FileChanged);
        }
        let held = root
            .try_lock()
            .map_err(|error| VaultPortError::Io(error.to_string()))?
            .ok_or(VaultPortError::PermissionDenied)?;
        // Check SQLite registration and pinned physical identity once more
        // while the advisory kernel lock is held. Return is NOT write authority.
        self.check_root()?;
        if root.identity() != expected_root {
            return Err(VaultPortError::FileChanged);
        }
        Ok(RegisteredLockObservation {
            workspace_id: self.workspace_id,
            root_identity: expected_root,
            lock_identity: held.identity(),
        })
    }


    /// Observe a shared existing lock OUTSIDE all registered vaults, using
    /// the physical OS root identity (not the local Core SQLite UUID) to
    /// select its scope. Neither a host-owned path nor mode 0700 attests
    /// hostile same-user custody. No file mutation authority is returned.
    pub(crate) fn inspect_external_filegate_lock(
        &self,
        custody_scope: &Path,
    ) -> Result<super::filegate_lock_custody::CustodyObservation, VaultPortError> {
        self.check_root()?;
        super::filegate_lock_custody::inspect_external_scope(
            &self.root_path,
            (self.initial.0, self.initial.1),
            || self.core.ui_state.workspace_roots()
                .map_err(|_| VaultPortError::PermissionDenied),
            custody_scope,
            || self.check_root(),
        )
    }

    fn check_root(&self) -> Result<(), VaultPortError> {
        let configured = self.core.ui_state.list_workspaces()
            .map_err(|_| VaultPortError::PermissionDenied)?;
        if !configured.iter().any(|item| {
            item.id == self.workspace_id
                && same_path(&canonical_path(Path::new(&item.path)), &self.root_path)
        }) {
            return Err(VaultPortError::PermissionDenied);
        }
        // A replaced pathname must never cause a silent switch to another
        // directory, even though the old descriptor is still readable.
        if pinned_identity(&self.pinned)? != self.initial
            || named_identity(&self.root_path)? != self.initial
        {
            return Err(VaultPortError::FileChanged);
        }
        Ok(())
    }

    /// Bind file identity by pinned handles without reading bytes or taking
    /// guest authority. A later read must verify this exact file ID.
    pub(crate) fn bind_plugin_file_identity(
        &self,
        relative: &SyncRelativePath,
    ) -> Result<PinnedFileIdentity, VaultPortError> {
        self.check_root()?;
        let file = self.pinned.identify_file(relative)?;
        self.check_root()?;
        Ok(file)
    }

    /// PLUGIN-04: descriptor-relative read of a closed editor document.
    /// The host must authorize first and revalidate the grant after reading.
    /// Reject hard-link aliases and a replaced file even with identical bytes.
    pub(crate) fn read_plugin_identified_bounded(
        &self,
        relative: &SyncRelativePath,
        expected_file: PinnedFileIdentity,
        max_bytes: u64,
    ) -> Result<LocalFileSnapshot, VaultPortError> {
        self.check_root()?;
        let path = self.root_path.join(relative.as_str());
        let _reservation = self.core.documents.reserve_sync_closed_document(&path)
            .map_err(admission_error)?;
        // Respect the same lock order as protected-original capture.
        let _gate = self.core.file_mutations.lock()
            .map_err(|_| VaultPortError::PermissionDenied)?;
        self.check_root()?;
        let first = self.pinned.read_identified_bounded(relative, max_bytes)?;
        let identity = first.identity.ok_or(VaultPortError::PermissionDenied)?;
        if identity != expected_file {
            return Err(VaultPortError::FileChanged);
        }
        self.check_root()?;
        let second = self.pinned.read_identified_bounded(relative, max_bytes)?;
        if second.identity != Some(identity)
            || first.snapshot.bytes != second.snapshot.bytes
            || first.snapshot.content_hash != second.snapshot.content_hash
        {
            return Err(VaultPortError::FileChanged);
        }
        self.check_root()?;
        Ok(second.snapshot)
    }

    /// A preflight only. Reserves a CLOSED editor session while reading, so
    /// neither a clean-but-open editor nor unsubmitted keystrokes may race this
    /// scan through DocumentHub::open. Other processes remain out of scope.
    pub(crate) fn read_closed_preflight(
        &self,
        relative: &SyncRelativePath,
        max_bytes: u64,
    ) -> Result<LocalFileSnapshot, VaultPortError> {
        self.check_root()?;
        let path = self.root_path.join(relative.as_str());
        let _reservation = self.core.documents.reserve_sync_closed_document(&path)
            .map_err(admission_error)?;
        self.check_root()?;
        let snapshot = self.pinned.read_bounded(relative, max_bytes)?;
        self.check_root()?;
        Ok(snapshot)
    }
}

fn io(error: std::io::Error) -> VaultPortError {
    VaultPortError::Io(error.to_string())
}

fn admission_error(error: SyncAdmissionError) -> VaultPortError {
    match error {
        SyncAdmissionError::DocumentOpen => VaultPortError::DirtyEditorBuffer,
        SyncAdmissionError::AlreadyReserved | SyncAdmissionError::LockUnavailable =>
            VaultPortError::PermissionDenied,
    }
}

fn reject_reparse_root(meta: &Metadata) -> Result<(), VaultPortError> {
    if !meta.is_dir() || meta.file_type().is_symlink() {
        return Err(VaultPortError::UnsafePath);
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x0000_0400;
        if meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0 {
            return Err(VaultPortError::UnsafePath);
        }
    }
    Ok(())
}

// OS-native file identity, not path spelling or last-modified timestamps.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
struct RootIdentity(u64, u64);

fn pinned_identity(root: &PinnedReadOnlyRoot) -> Result<RootIdentity, VaultPortError> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        let meta = root.root_metadata()?;
        Ok(RootIdentity(meta.dev(), meta.ino()))
    }
    #[cfg(windows)]
    {
        let (volume, index) = root.root_win_identity()?;
        Ok(RootIdentity(u64::from(volume), index))
    }
    #[cfg(not(any(unix, windows)))]
    {
        let _ = root;
        Err(VaultPortError::PermissionDenied)
    }
}

fn named_identity(path: &Path) -> Result<RootIdentity, VaultPortError> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        let meta = fs::symlink_metadata(path).map_err(io)?;
        reject_reparse_root(&meta)?;
        Ok(RootIdentity(meta.dev(), meta.ino()))
    }
    #[cfg(windows)]
    {
        let root = super::pinned_windows::open_root(path)?;
        let (volume, index) = super::pinned_windows::file_identity(&root)?;
        Ok(RootIdentity(u64::from(volume), index))
    }
    #[cfg(not(any(unix, windows)))]
    {
        let _ = path;
        Err(VaultPortError::PermissionDenied)
    }
}

#[cfg(test)]
#[path = "local_create_tests.rs"]
mod local_create_tests;

#[cfg(test)]
mod tests {
    include!("host_admission_tests.rs");
}
