//! Bounded preimage capture and revalidation under the existing host admission.
use super::*;

#[allow(dead_code)]
impl<'a> RegisteredReadAdmission<'a> {
    /// Capture a live, registered original into the durable SQLite store.
    /// The editor stays reserved until a *second* pinned read proves the same
    /// source file ID and bytes remain visible. Other processes can still race,
    /// so this MUST NOT be used as a File Gate or overwrite authorization.
    pub(crate) fn preserve_closed_original(
        &self,
        relative: &SyncRelativePath,
        expected_hash: &str,
        operation: OperationId,
        store: &mut SqliteProtectionStore,
    ) -> Result<ProtectionOutcome, BoundCaptureError> {
        self.preserve_with_hook(relative, expected_hash, operation, store, || {})
    }

    pub(super) fn preserve_with_hook(
        &self,
        relative: &SyncRelativePath,
        expected_hash: &str,
        operation: OperationId,
        store: &mut SqliteProtectionStore,
        before_store: impl FnOnce(),
    ) -> Result<ProtectionOutcome, BoundCaptureError> {
        // The database is provided by the trusted host and must not sit inside
        // the sync root. This check is a *negative* safety check, not positive
        // authentication of app-data ownership/permissions.
        let storage = canonical_path(store.database_path());
        if storage.starts_with(&self.root_path) {
            return Err(VaultPortError::PermissionDenied.into());
        }
        self.check_root()?;
        let target = self.root_path.join(relative.as_str());
        let _reservation = self.core.documents.reserve_sync_closed_document(&target)
            .map_err(admission_error)?;
        // Reservation briefly locks sessions, then releases that mutex.
        // The File Gate lock is acquired after it, and held through the
        // second read. Existing editor/shell Gate mutations cannot race the
        // durability transaction. It does NOT lock external processes.
        let _file_guard = self.core.file_mutations.lock()
            .map_err(|_| BoundCaptureError::Admission(VaultPortError::PermissionDenied))?;
        self.check_root()?;
        let original = self.pinned.read_identified_bounded(
            relative, MAX_PROTECTED_ORIGINAL_BYTES as u64)?;
        if original.snapshot.content_hash != expected_hash {
            return Err(BoundCaptureError::OriginalHashMismatch);
        }
        let file_identity = original.identity.ok_or(VaultPortError::PermissionDenied)?;
        before_store();
        self.check_root()?;
        let result = store.store_bound_preimage(
            operation, relative, expected_hash, &original.snapshot.bytes,
            PinnedFileIdentity { device: self.initial.0, file: self.initial.1 },
            file_identity,
        )?;
        self.check_root()?;
        let fresh = self.pinned.read_identified_bounded(
            relative, MAX_PROTECTED_ORIGINAL_BYTES as u64)?;
        if fresh.identity != Some(file_identity)
            || fresh.snapshot.content_hash != original.snapshot.content_hash
            || fresh.snapshot.bytes != original.snapshot.bytes
        {
            // A durable preimage may already exist, but a changed file cannot
            // receive any implied authorization through this result.
            return Err(VaultPortError::FileChanged.into());
        }
        Ok(result)
    }

    /// Recheck a durable preimage against the current, registered OS file IDs.
    ///
    /// This is a read-only diagnostic used before designing the native
    /// mutation transaction. Returning Ok DOES NOT grant local write, rename,
    /// trash, preservation-receipt or sync-baseline authority: another
    /// process may swap the pathname immediately after this method returns.
    /// A future executor must keep pinned parent/file handles and its final
    /// mutation in one platform-specific atomic/admitted operation.
    pub(crate) fn revalidate_bound_preimage(
        &self,
        relative: &SyncRelativePath,
        expected_hash: &str,
        operation: OperationId,
        store: &SqliteProtectionStore,
    ) -> Result<(), BoundCaptureError> {
        // Mirror capture's negative app-data guard. A workspace-local SQLite
        // copy is not durable isolation from remote sync or user edits.
        if canonical_path(store.database_path()).starts_with(&self.root_path) {
            return Err(VaultPortError::PermissionDenied.into());
        }
        self.check_root()?;
        let path = self.root_path.join(relative.as_str());
        let _reservation = self.core.documents.reserve_sync_closed_document(&path)
            .map_err(admission_error)?;
        let _gate = self.core.file_mutations.lock()
            .map_err(|_| BoundCaptureError::Admission(VaultPortError::PermissionDenied))?;
        self.check_root()?;

        let saved = store.read_bound_preimage(operation)?
            .ok_or(ProtectionStoreError::UnboundOriginal)?;
        self.require_saved_preimage(&saved, relative, expected_hash)?;

        let first = self.pinned.read_identified_bounded(
            relative, MAX_PROTECTED_ORIGINAL_BYTES as u64)?;
        verification::check_preimage_read(&first, &saved, expected_hash)?;
        self.check_root()?;
        let second = self.pinned.read_identified_bounded(
            relative, MAX_PROTECTED_ORIGINAL_BYTES as u64)?;
        verification::check_preimage_read(&second, &saved, expected_hash)?;
        self.check_root()?;
        Ok(())
    }
}
