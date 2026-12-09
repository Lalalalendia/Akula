//! Private admission and evidence verification. Lock lifetimes stay in the caller.
use super::*;
use crate::sync::{JournalRecord, VaultId};
use super::super::pinned_read::IdentifiedRead;
use super::super::protection_store::BoundProtectedOriginal;

pub(super) fn check_preimage_read(read: &IdentifiedRead, saved: &BoundProtectedOriginal, expected_hash: &str) -> Result<(), BoundCaptureError> {
    if read.identity != Some(saved.file)
        || read.snapshot.content_hash != expected_hash
        || read.snapshot.bytes != saved.original.bytes
    {
        return Err(VaultPortError::FileChanged.into());
    }
    Ok(())
}

pub(super) fn load_staged_create(journal: &SqliteSyncJournal, cache: &SqliteDagStore, operation: OperationId, expected_vault: VaultId, expected_profile_id: Option<&str>) -> Result<(JournalRecord, Vec<u8>), LocalCreateError> {
    let record = journal.get(operation)?
        .ok_or(LocalCreateError::InvalidStagedIntent)?;
    if record.phase != JournalPhase::Staged
        || record.intent.action != JournalAction::StageDownload
        || record.intent.remote_guard.is_some()
        || record.intent.vault_id != expected_vault
        || expected_profile_id.is_some_and(|id| id != record.intent.profile_id)
        || record.intent.expected_baseline.is_some()
        || record.staged_hash.as_deref()
            != Some(record.intent.expected_content_hash.as_str())
        || journal.baseline(record.intent.vault_id, record.intent.document_id)?.is_some()
    {
        return Err(LocalCreateError::InvalidStagedIntent);
    }
    let bytes = cache.verified_blob(&record.intent.expected_content_hash)?;
    if bytes.len() > MAX_PROTECTED_ORIGINAL_BYTES {
        return Err(LocalCreateError::InvalidStagedIntent);
    }
    Ok((record, bytes))
}

pub(super) fn capture_verified_archive(parent: &std::fs::File, operation: OperationId, leaf: &str, case: &LocalRecoveryEvidenceCase) -> Result<(Option<Vec<u8>>, Option<Vec<u8>>), LocalRecoveryError> {
    let (stage, final_name) = local_recovery::capture_names(
        parent, operation, leaf, &case.evidence,
        &case.expected_content_hash, MAX_PROTECTED_ORIGINAL_BYTES as u64,
    )?;
    // Copy bytes only after comparing current names again against the
    // historical identities. This still cannot prevent another process
    // changing the vault immediately after a successful archive.
    let observed = local_recovery::inspect_names(
        parent, operation, leaf, &case.expected_content_hash,
        MAX_PROTECTED_ORIGINAL_BYTES as u64,
    )?;
    if observed.0 != case.evidence.stage || observed.1 != case.evidence.final_name {
        return Err(LocalRecoveryError::UnstableObservation);
    }
    Ok((stage, final_name))
}

impl RegisteredReadAdmission<'_> {
    pub(super) fn require_saved_preimage(&self, saved: &BoundProtectedOriginal, relative: &SyncRelativePath, expected_hash: &str) -> Result<(), BoundCaptureError> {
        if saved.original.path != *relative
            || saved.original.content_hash != expected_hash
        {
            return Err(ProtectionStoreError::OperationCollision.into());
        }
        let root_id = PinnedFileIdentity {
            device: self.initial.0,
            file: self.initial.1,
        };
        if saved.root != root_id {
            return Err(VaultPortError::FileChanged.into());
        }
        Ok(())
    }

    pub(super) fn verify_create_parent(&self, relative: &SyncRelativePath) -> Result<(std::fs::File, PinnedFileIdentity, std::fs::File), LocalCreateError> {
        let parent = self.pinned.open_parent_for_create(&self.root_path, relative)?;
        let parent_id = local_create::directory_identity(&parent)?;
        self.reject_existing_portable_collision(relative)?;
        let refreshed = self.pinned.open_parent_for_create(&self.root_path, relative)?;
        if local_create::directory_identity(&refreshed)? != parent_id {
            return Err(VaultPortError::FileChanged.into());
        }
        self.check_root()?;
        Ok((parent, parent_id, refreshed))
    }

    pub(super) fn verify_create_readback(&self, relative: &SyncRelativePath, parent_id: PinnedFileIdentity, record: &JournalRecord, bytes: &[u8], outcome: &UnconfirmedLocalCreate) -> Result<(std::fs::File, IdentifiedRead), LocalCreateError> {
        // The OS publication has happened. Any error below is ambiguous:
        // leave the staged journal intact and require recovery/readback.
        let fresh_parent = self.pinned.open_parent_for_create(&self.root_path, relative)
            .map_err(|_| LocalCreateError::PublicationUncertain)?;
        if local_create::directory_identity(&fresh_parent)
            .map_err(|_| LocalCreateError::PublicationUncertain)? != parent_id
        {
            return Err(LocalCreateError::PublicationUncertain);
        }
        self.check_root().map_err(|_| LocalCreateError::PublicationUncertain)?;
        let observed = self.pinned.read_identified_bounded(
            relative, MAX_PROTECTED_ORIGINAL_BYTES as u64,
        ).map_err(|_| LocalCreateError::PublicationUncertain)?;
        if observed.identity != Some(outcome.file)
            || observed.snapshot.content_hash != record.intent.expected_content_hash
            || observed.snapshot.bytes != bytes
        {
            return Err(LocalCreateError::PublicationUncertain);
        }
        self.check_root().map_err(|_| LocalCreateError::PublicationUncertain)?;
        Ok((fresh_parent, observed))
    }

    // Informational only: the uninterrupted Unix path has already verified the published bytes and parent sync.
    #[cfg(unix)]
    pub(super) fn record_create_observation(&self, journal: &SqliteSyncJournal, operation: OperationId, record: &JournalRecord, parent_id: PinnedFileIdentity, outcome: &UnconfirmedLocalCreate) -> Result<(), LocalCreateError> {
        if !outcome.native_parent_synced {
            return Err(LocalCreateError::PublicationUncertain);
        }
        let observation = super::super::journal::NativeLocalPublicationObservation {
            operation_id: operation,
            vault_id: record.intent.vault_id,
            path: record.intent.path.clone(),
            expected_content_hash: record.intent.expected_content_hash.clone(),
            parent: parent_id,
            final_file: outcome.file,
            byte_length: outcome.byte_length,
        };
        journal.record_native_local_publication_observation_once(&observation)
            .map_err(|_| LocalCreateError::PublicationUncertain)?;
        self.check_root().map_err(|_| LocalCreateError::PublicationUncertain)?;
        Ok(())
    }
}
