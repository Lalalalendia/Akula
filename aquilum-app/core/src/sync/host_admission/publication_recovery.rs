//! Local publication recovery, evidence and operator review; no new write authority.
use super::*;

#[allow(dead_code)]
impl<'a> RegisteredReadAdmission<'a> {
    /// SYNC-05e-3: fail-closed admission for read-only recovery of a
    /// cloud-vault publication whose UUID differs from the local workspace.
    /// This is not File Gate permission, provenance, or a baseline receipt.
    #[cfg(feature = "sync-s3")]
    fn checked_registered_s3_recovery_scope(
        &self,
        operation: OperationId,
        journal: &SqliteSyncJournal,
        bindings: &super::super::profile_binding::SqliteRegisteredS3Bindings,
        profile: &super::super::S3ConnectionProfile,
        keyspace: &super::super::S3Keyspace,
    ) -> Result<super::super::VaultId, LocalRecoveryError> {
        self.check_root()?;
        journal.require_appdata_outside_vault(&self.root_path)?;
        let bound = bindings.load_for_registered(self)
            .map_err(|_| LocalRecoveryError::Admission(VaultPortError::PermissionDenied))?
            .ok_or(LocalRecoveryError::Admission(VaultPortError::PermissionDenied))?;
        if !bound.matches_remote(profile, keyspace) {
            return Err(LocalRecoveryError::Admission(VaultPortError::PermissionDenied));
        }
        let record = journal.get(operation)?.ok_or(LocalRecoveryError::MissingTicket)?;
        let expected_key = keyspace.immutable_blob_key(&record.intent.expected_content_hash)
            .map_err(|_| LocalRecoveryError::Admission(VaultPortError::PermissionDenied))?;
        if record.intent.action != JournalAction::StageDownload
            || record.intent.vault_id != bound.vault_id
            || record.intent.profile_id != bound.profile_id
            || record.intent.remote_object_id != expected_key
            || record.intent.remote_guard.is_some()
            || record.intent.expected_baseline.is_some()
            || record.phase != JournalPhase::Staged
            || record.staged_hash.as_deref()
                != Some(record.intent.expected_content_hash.as_str())
        {
            return Err(LocalRecoveryError::Admission(VaultPortError::PermissionDenied));
        }
        self.check_root()?;
        Ok(bound.vault_id)
    }

    /// SYNC-04g-M1c: inspect exactly one durable publication-attempt ticket.
    /// Does not write/delete/quarantine/release the attempt or update a
    /// confirmed remote baseline. A final name matching expected bytes is
    /// NOT proof that this operation created it. Two checked reads are not
    /// an interprocess atomic filesystem snapshot.
    pub(crate) fn inspect_local_publication(
        &self, operation: OperationId, journal: &SqliteSyncJournal,
    ) -> Result<ReadOnlyLocalPublicationEvidence, LocalRecoveryError> {
        self.inspect_local_publication_with_hook(operation, journal, || {})
    }

    pub(super) fn inspect_local_publication_with_hook(
        &self, operation: OperationId, journal: &SqliteSyncJournal,
        before_second: impl FnOnce(),
    ) -> Result<ReadOnlyLocalPublicationEvidence, LocalRecoveryError> {
        self.inspect_local_publication_for_vault_with_hook(
            operation, journal, super::super::VaultId::from_uuid(self.workspace_id), before_second,
        )
    }

    /// Inspect exactly one cloud-origin publication under an existing,
    /// registered SQLite profile. Matching bytes never grant write authority.
    #[cfg(feature = "sync-s3")]
    pub(crate) fn inspect_local_publication_for_registered_s3(
        &self, operation: OperationId, journal: &SqliteSyncJournal,
        bindings: &super::super::profile_binding::SqliteRegisteredS3Bindings,
        profile: &super::super::S3ConnectionProfile, keyspace: &super::super::S3Keyspace,
    ) -> Result<ReadOnlyLocalPublicationEvidence, LocalRecoveryError> {
        let vault = self.checked_registered_s3_recovery_scope(
            operation, journal, bindings, profile, keyspace,
        )?;
        self.inspect_local_publication_for_vault_with_hook(operation, journal, vault, || {})
    }

    fn inspect_local_publication_for_vault_with_hook(
        &self, operation: OperationId, journal: &SqliteSyncJournal,
        expected_vault: super::super::VaultId, before_second: impl FnOnce(),
    ) -> Result<ReadOnlyLocalPublicationEvidence, LocalRecoveryError> {
        let ticket = journal.local_publication_review_queue()?
            .into_iter().find(|entry| entry.operation_id == operation)
            .ok_or(LocalRecoveryError::MissingTicket)?;
        if ticket.vault_id != expected_vault {
            return Err(LocalRecoveryError::Admission(VaultPortError::PermissionDenied));
        }
        let relative = &ticket.path;
        self.check_root()?;
        let target = self.root_path.join(relative.as_str());
        let _reservation = self.core.documents.reserve_sync_closed_document(&target)
            .map_err(admission_error)?;
        let _gate = self.core.file_mutations.lock()
            .map_err(|_| VaultPortError::PermissionDenied)?;
        self.check_root()?;

        let parent = self.pinned.open_parent_for_inspection(relative)?;
        let parent_identity = local_create::directory_identity(&parent)?;
        let leaf = relative.as_str().rsplit('/').next()
            .ok_or(LocalRecoveryError::Admission(VaultPortError::UnsafePath))?;
        let (first_stage, first_final) = local_recovery::inspect_names(
            &parent, operation, leaf, &ticket.expected_content_hash,
            MAX_PROTECTED_ORIGINAL_BYTES as u64,
        )?;
        self.check_root()?;
        before_second();
        let (stage, final_name) = local_recovery::inspect_names(
            &parent, operation, leaf, &ticket.expected_content_hash,
            MAX_PROTECTED_ORIGINAL_BYTES as u64,
        )?;
        if first_stage != stage || first_final != final_name {
            return Err(LocalRecoveryError::UnstableObservation);
        }
        // An external process can detach a pinned former directory. Require
        // the registered path to reach that same directory at return time.
        let current_parent = self.pinned.open_parent_for_inspection(relative)
            .map_err(|_| LocalRecoveryError::UnstableObservation)?;
        if local_create::directory_identity(&current_parent)
            .map_err(|_| LocalRecoveryError::UnstableObservation)? != parent_identity
        {
            return Err(LocalRecoveryError::UnstableObservation);
        }
        self.check_root()?;
        let assessment = local_recovery::classify(&stage, &final_name);
        Ok(ReadOnlyLocalPublicationEvidence {
            operation_id: operation, parent_identity,
            stage, final_name, assessment,
        })
    }

    /// M1d-a: durably record the FIRST read-only recovery observation.
    ///
    /// The OS descriptors, closed-document reservation and File Gate are held
    /// during inspect_local_publication. The record below is explicitly a
    /// historical snapshot: external writers can race after that inspection.
    /// This API has no way to release the claim, move/delete a stage,
    /// approve provenance or commit a confirmed cloud baseline.
    pub(crate) fn record_local_recovery_evidence(
        &self, operation: OperationId, journal: &SqliteSyncJournal,
    ) -> Result<LocalRecoveryEvidenceCase, LocalRecoveryError> {
        self.record_local_recovery_evidence_for_vault(
            operation, journal, super::super::VaultId::from_uuid(self.workspace_id),
        )
    }

    #[cfg(feature = "sync-s3")]
    pub(crate) fn record_local_recovery_evidence_for_registered_s3(
        &self, operation: OperationId, journal: &SqliteSyncJournal,
        bindings: &super::super::profile_binding::SqliteRegisteredS3Bindings,
        profile: &super::super::S3ConnectionProfile, keyspace: &super::super::S3Keyspace,
    ) -> Result<LocalRecoveryEvidenceCase, LocalRecoveryError> {
        let vault = self.checked_registered_s3_recovery_scope(
            operation, journal, bindings, profile, keyspace,
        )?;
        self.record_local_recovery_evidence_for_vault(operation, journal, vault)
    }

    fn record_local_recovery_evidence_for_vault(
        &self, operation: OperationId, journal: &SqliteSyncJournal,
        expected_vault: super::super::VaultId,
    ) -> Result<LocalRecoveryEvidenceCase, LocalRecoveryError> {
        // Durable forensic evidence is itself a SQLite write. A journal
        // inside the registered vault could be externally modified or synced,
        // so reject it before recording any recovery evidence. Pure read-only
        // inspection remains separately available.
        journal.require_appdata_outside_vault(&self.root_path)?;
        let evidence = self.inspect_local_publication_for_vault_with_hook(
            operation, journal, expected_vault, || {},
        )?;
        self.check_root()?;
        let ticket = journal.local_publication_review_queue()?
            .into_iter().find(|entry| entry.operation_id == operation)
            .ok_or(LocalRecoveryError::MissingTicket)?;
        if ticket.vault_id != expected_vault {
            return Err(LocalRecoveryError::Admission(VaultPortError::PermissionDenied));
        }
        let case = LocalRecoveryEvidenceCase {
            operation_id: operation,
            vault_id: ticket.vault_id,
            relative_path: ticket.path,
            expected_content_hash: ticket.expected_content_hash,
            evidence,
        };
        journal.record_local_recovery_case_once(&case)?;
        Ok(case)
    }

    /// M1d-b: preserve a COPY of the first incident's stage and/or final
    /// bytes in host app-data SQLite. No vault names are deleted, renamed,
    /// hidden or unlocked. A final hash-match is NOT ownership proof.
    pub(crate) fn archive_local_recovery_copy(
        &self, operation: OperationId, journal: &SqliteSyncJournal,
    ) -> Result<LocalRecoveryArchivedCopy, LocalRecoveryError> {
        self.archive_local_recovery_copy_for_vault(
            operation, journal, super::super::VaultId::from_uuid(self.workspace_id),
        )
    }

    #[cfg(feature = "sync-s3")]
    pub(crate) fn archive_local_recovery_copy_for_registered_s3(
        &self, operation: OperationId, journal: &SqliteSyncJournal,
        bindings: &super::super::profile_binding::SqliteRegisteredS3Bindings,
        profile: &super::super::S3ConnectionProfile, keyspace: &super::super::S3Keyspace,
    ) -> Result<LocalRecoveryArchivedCopy, LocalRecoveryError> {
        let vault = self.checked_registered_s3_recovery_scope(
            operation, journal, bindings, profile, keyspace,
        )?;
        self.archive_local_recovery_copy_for_vault(operation, journal, vault)
    }

    fn archive_local_recovery_copy_for_vault(
        &self, operation: OperationId, journal: &SqliteSyncJournal,
        expected_vault: super::super::VaultId,
    ) -> Result<LocalRecoveryArchivedCopy, LocalRecoveryError> {
        // An attacker-controlled sync folder must never become the location
        // of an archive / WAL / SHM sidecar. The journal's host app-data path
        // is checked before archive bytes are written.
        journal.require_appdata_outside_vault(&self.root_path)?;
        let case = journal.read_local_recovery_case(operation)?
            .ok_or(LocalRecoveryError::MissingTicket)?;
        if case.vault_id != expected_vault
            || case.evidence.operation_id != operation
        {
            return Err(LocalRecoveryError::Admission(VaultPortError::PermissionDenied));
        }
        self.check_root()?;
        let relative = &case.relative_path;
        let target = self.root_path.join(relative.as_str());
        let _reservation = self.core.documents.reserve_sync_closed_document(&target)
            .map_err(admission_error)?;
        let _gate = self.core.file_mutations.lock()
            .map_err(|_| VaultPortError::PermissionDenied)?;
        self.check_root()?;

        let parent = self.pinned.open_parent_for_inspection(relative)?;
        let parent_id = local_create::directory_identity(&parent)?;
        if parent_id != case.evidence.parent_identity {
            return Err(LocalRecoveryError::UnstableObservation);
        }
        let leaf = relative.as_str().rsplit('/').next()
            .ok_or(LocalRecoveryError::Admission(VaultPortError::UnsafePath))?;
        let (stage, final_name) = verification::capture_verified_archive(&parent, operation, leaf, &case)?;
        let current_parent = self.pinned.open_parent_for_inspection(relative)
            .map_err(|_| LocalRecoveryError::UnstableObservation)?;
        if local_create::directory_identity(&current_parent)
            .map_err(|_| LocalRecoveryError::UnstableObservation)? != parent_id
        {
            return Err(LocalRecoveryError::UnstableObservation);
        }
        self.check_root()?;
        // A single INSERT/COMMIT writes durable independent bytes without
        // clearing the permanent local publication/recovery review tickets.
        let result = journal.record_local_recovery_copy_once(
            operation, stage.as_deref(), final_name.as_deref(),
        )?;
        Ok(result)
    }

    /// Host-scoped, metadata-only operator preview. The native UI must still
    /// authenticate an actual local operator and obtain explicit confirmation;
    /// the internal API alone does not prove identity or UI consent.
    pub(crate) fn recovery_operator_preview(
        &self, operation: OperationId, journal: &SqliteSyncJournal,
    ) -> Result<LocalRecoveryReviewSnapshot, LocalRecoveryError> {
        self.recovery_operator_preview_for_vault(
            operation, journal, super::super::VaultId::from_uuid(self.workspace_id),
        )
    }

    #[cfg(feature = "sync-s3")]
    pub(crate) fn recovery_operator_preview_for_registered_s3(
        &self, operation: OperationId, journal: &SqliteSyncJournal,
        bindings: &super::super::profile_binding::SqliteRegisteredS3Bindings,
        profile: &super::super::S3ConnectionProfile, keyspace: &super::super::S3Keyspace,
    ) -> Result<LocalRecoveryReviewSnapshot, LocalRecoveryError> {
        let vault = self.checked_registered_s3_recovery_scope(
            operation, journal, bindings, profile, keyspace,
        )?;
        self.recovery_operator_preview_for_vault(operation, journal, vault)
    }

    fn recovery_operator_preview_for_vault(
        &self, operation: OperationId, journal: &SqliteSyncJournal,
        expected_vault: super::super::VaultId,
    ) -> Result<LocalRecoveryReviewSnapshot, LocalRecoveryError> {
        self.check_root()?;
        journal.require_appdata_outside_vault(&self.root_path)?;
        let preview = journal.recovery_review_snapshot(operation)?;
        if preview.vault_id != expected_vault {
            return Err(LocalRecoveryError::Admission(VaultPortError::PermissionDenied));
        }
        self.check_root()?;
        Ok(preview)
    }

    /// Only two safe dispositions exist: KeepBlocked and EscalateManualReview.
    /// This records an explicit, revision-bound review event in app-data.
    /// There is NO code path to move/delete/retry a user file or clear an
    /// M1b one-shot publication claim or remote Sync baseline.
    pub(crate) fn record_recovery_operator_review(
        &self,
        operation: OperationId,
        displayed_path: &SyncRelativePath,
        displayed_archive_fingerprint: &str,
        displayed_review_count: u32,
        displayed_previous_digest: &str,
        disposition: RecoveryReviewDisposition,
        reason: &str,
        journal: &mut SqliteSyncJournal,
    ) -> Result<LocalRecoveryReviewEvent, LocalRecoveryError> {
        self.record_recovery_operator_review_for_vault(
            operation, displayed_path, displayed_archive_fingerprint,
            displayed_review_count, displayed_previous_digest,
            disposition, reason, journal,
            super::super::VaultId::from_uuid(self.workspace_id),
        )
    }

    /// Only blocked/manual-review events; never replay, unlink or commit.
    #[cfg(feature = "sync-s3")]
    pub(crate) fn record_recovery_operator_review_for_registered_s3(
        &self,
        operation: OperationId,
        displayed_path: &SyncRelativePath,
        displayed_archive_fingerprint: &str,
        displayed_review_count: u32,
        displayed_previous_digest: &str,
        disposition: RecoveryReviewDisposition,
        reason: &str,
        journal: &mut SqliteSyncJournal,
        bindings: &super::super::profile_binding::SqliteRegisteredS3Bindings,
        profile: &super::super::S3ConnectionProfile, keyspace: &super::super::S3Keyspace,
    ) -> Result<LocalRecoveryReviewEvent, LocalRecoveryError> {
        let vault = self.checked_registered_s3_recovery_scope(
            operation, journal, bindings, profile, keyspace,
        )?;
        self.record_recovery_operator_review_for_vault(
            operation, displayed_path, displayed_archive_fingerprint,
            displayed_review_count, displayed_previous_digest,
            disposition, reason, journal, vault,
        )
    }

    fn record_recovery_operator_review_for_vault(
        &self,
        operation: OperationId,
        displayed_path: &SyncRelativePath,
        displayed_archive_fingerprint: &str,
        displayed_review_count: u32,
        displayed_previous_digest: &str,
        disposition: RecoveryReviewDisposition,
        reason: &str,
        journal: &mut SqliteSyncJournal,
        expected_vault: super::super::VaultId,
    ) -> Result<LocalRecoveryReviewEvent, LocalRecoveryError> {
        let snapshot = self.recovery_operator_preview_for_vault(
            operation, journal, expected_vault,
        )?;
        if snapshot.path != *displayed_path
            || snapshot.archive_fingerprint != displayed_archive_fingerprint
            || snapshot.review_count != displayed_review_count
            || snapshot.latest_event_digest != displayed_previous_digest
        {
            return Err(LocalRecoveryError::Journal(JournalError::StaleRecoveryReview));
        }
        let target = self.root_path.join(displayed_path.as_str());
        let _reservation = self.core.documents.reserve_sync_closed_document(&target)
            .map_err(admission_error)?;
        let _gate = self.core.file_mutations.lock()
            .map_err(|_| VaultPortError::PermissionDenied)?;
        self.check_root()?;
        journal.require_appdata_outside_vault(&self.root_path)?;
        let recorded = journal.append_recovery_review(
            operation, expected_vault,
            displayed_path, displayed_archive_fingerprint,
            displayed_review_count, displayed_previous_digest,
            disposition, reason,
        )?;
        self.check_root()?;
        Ok(recorded)
    }
}
