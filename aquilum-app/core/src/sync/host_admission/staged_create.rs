//! Additive staged creation and portable collision checks under the original custody locks.
use super::*;

#[allow(dead_code)]
impl<'a> RegisteredReadAdmission<'a> {
    /// SYNC-04g-M1: a private, additive-only local create experiment. This
    /// intentionally does NOT implement VaultPort or advance the journal
    /// past Staged; a real executor/recovery gate is still required.
    pub(crate) fn create_staged_if_absent(
        &self, operation: OperationId, journal: &SqliteSyncJournal,
        cache: &SqliteDagStore,
    ) -> Result<UnconfirmedLocalCreate, LocalCreateError> {
        self.create_staged_with_hook(operation, journal, cache, || {})
    }

    pub(super) fn create_staged_with_hook(
        &self, operation: OperationId, journal: &SqliteSyncJournal,
        cache: &SqliteDagStore, before_publish: impl FnOnce(),
    ) -> Result<UnconfirmedLocalCreate, LocalCreateError> {
        // Preserve the original M1 local-identity contract. Remote S3 vaults
        // use the separate explicitly bound entrypoint, never this one.
        self.create_staged_with_bound_vault_and_hook(
            operation, journal, cache,
            super::super::VaultId::from_uuid(self.workspace_id), None, before_publish,
        )
    }

    /// SYNC-05e-6: S3 additive-only local publication under a PINNED,
    /// held interprocess OS lock. Two cooperating Akula Core processes on the
    /// same physical workspace cannot publish simultaneously through this API.
    ///
    /// The lock MUST pre-exist in external host custody and be durably bound
    /// to the shared VaultId and physical root in app-data. No auto-bootstrap,
    /// rewrite, or fallback on a missing/busy lock. Advisory locks alone cannot
    /// stop a hostile same-user process replacing the lock's pathname.
    /// Never grants baseline, overwrite, trash or cross-process File Gate rights.
    #[cfg(feature = "sync-s3")]
    pub(crate) fn create_staged_if_absent_for_registered_s3(
        &self, operation: OperationId, journal: &SqliteSyncJournal,
        cache: &SqliteDagStore,
        bindings: &super::super::profile_binding::SqliteRegisteredS3Bindings,
        profile: &super::super::S3ConnectionProfile, keyspace: &super::super::S3Keyspace,
        custody: &super::super::filegate_custody_identity::SqliteCustodyIdentityStore,
        custody_scope: &Path,
    ) -> Result<UnconfirmedLocalCreate, LocalCreateError> {
        let denied = || LocalCreateError::Admission(VaultPortError::PermissionDenied);
        let binding = bindings.load_for_registered(self)
            .map_err(|_| denied())?
            .ok_or(LocalCreateError::InvalidStagedIntent)?;
        if !binding.matches_remote(profile, keyspace) {
            return Err(LocalCreateError::InvalidStagedIntent);
        }
        let intent = journal.get(operation)?
            .ok_or(LocalCreateError::InvalidStagedIntent)?.intent;
        let expected_key = keyspace.immutable_blob_key(&intent.expected_content_hash)
            .map_err(|_| LocalCreateError::InvalidStagedIntent)?;
        if intent.remote_object_id != expected_key {
            return Err(LocalCreateError::InvalidStagedIntent);
        }
        journal.require_appdata_outside_vault(&self.root_path)?;

        // Use the same validated lock *lifetime* as the already merged
        // cooperative File Gate + HistoryService experiment (#193). It
        // checks exact persisted physical custody IDs, registered root and
        // external namespace/owner/DACL both before and after the callback.
        // Do not take a second OS lock inside native File Gate.
        //
        // If any *post*-check fails, publication may already have happened.
        // The caller MUST report an ambiguous HOLD instead of blind replay.
        let mut entered = false;
        let outcome = custody.with_cooperative_writer_lifetime(
            self, binding.vault_id, custody_scope, || {
                entered = true;
                // Revalidate the S3 configuration WHILE the OS lock is held.
                if bindings.load_for_registered(self).map_err(|_| denied())?
                    .as_ref() != Some(&binding)
                {
                    return Err(denied());
                }
                let published = self.create_staged_with_bound_vault_and_hook(
                    operation, journal, cache, binding.vault_id,
                    Some(binding.profile_id.as_str()), || {},
                );
                if published.is_ok() {
                    if bindings.load_for_registered(self)
                        .map_err(|_| LocalCreateError::PublicationUncertain)?
                        .as_ref() != Some(&binding)
                    {
                        return Err(LocalCreateError::PublicationUncertain);
                    }
                }
                published
            },
        );
        match outcome {
            Ok(published) => published,
            // Even if the filesystem publish finished, a revoked lock or
            // altered root/ACL during postflight is never reported as ACK.
            Err(_) if entered => Err(LocalCreateError::PublicationUncertain),
            Err(_) => Err(denied()),
        }
    }

    fn create_staged_with_bound_vault_and_hook(
        &self, operation: OperationId, journal: &SqliteSyncJournal,
        cache: &SqliteDagStore, expected_vault: super::super::VaultId,
        expected_profile_id: Option<&str>, before_publish: impl FnOnce(),
    ) -> Result<UnconfirmedLocalCreate, LocalCreateError> {
        // This internal additive publisher takes Core.file_mutations directly
        // rather than the installed-host SQLite enrollment epoch. Until a
        // verified shared host epoch spans the ENTIRE primary publication,
        // the mandatory installed-host flavor MUST refuse before disk writes.
        // This also covers the S3-bound additive receiver (#296); a private
        // OS lock in its own appdata is not machine-wide write authorization.
        #[cfg(feature = "host-custody")]
        if self.core.requires_installed_host_epoch() {
            return Err(LocalCreateError::Admission(VaultPortError::PermissionDenied));
        }
        let (record, bytes) = verification::load_staged_create(journal, cache, operation, expected_vault, expected_profile_id)?;
        let relative = &record.intent.path;
        self.check_root()?;
        // All native WAL evidence and journal sidecars must stay outside the
        // registered vault even for the existing local-only creation path.
        journal.require_appdata_outside_vault(&self.root_path)?;
        let target = self.root_path.join(relative.as_str());
        let _reservation = self.core.documents.reserve_sync_closed_document(&target)
            .map_err(admission_error)?;
        let _gate = self.core.file_mutations.lock()
            .map_err(|_| VaultPortError::PermissionDenied)?;
        self.check_root()?;

        // Read and write are always relative to an OS directory handle. The
        // root registry and the on-path parent ID are checked both before
        // publication and after it; other processes can still race.
        let (parent, parent_id, _refreshed) = self.verify_create_parent(relative)?;

        let leaf = relative.as_str().rsplit('/').next()
            .ok_or(LocalCreateError::InvalidStagedIntent)?;
        // A FULL-sync SQLite INSERT is the last admission barrier before
        // creating the first stage file. Uncertain results, crashes and even
        // successful publications leave this durable one-shot claim intact.
        // A different process or later run must inspect, never blindly retry.
        journal.record_local_publication_attempt_once(&record.intent)?;
        let outcome = local_create::create_with_hook(
            &parent, leaf, operation, &bytes, before_publish,
        ).map_err(|error| match error {
            // No-replace has a defined and non-destructive collision result.
            VaultPortError::DestinationExists =>
                LocalCreateError::Admission(VaultPortError::DestinationExists),
            // Any other OS result may follow a successful publish whose
            // acknowledgement or durability check was lost. Never replay.
            _ => LocalCreateError::PublicationUncertain,
        })?;
        let (_fresh_parent, _observed) = self.verify_create_readback(relative, parent_id, &record, &bytes, &outcome)?;

        #[cfg(unix)]
        self.record_create_observation(journal, operation, &record, parent_id, &outcome)?;
        // No Windows directory durability attestation exists yet.
        Ok(outcome)
    }

    /// Conservative portable collision preflight. It is NOT the no-replace
    /// guarantee: the OS rename predicate below enforces that atomically.
    /// A directory swapped by an external process may invalidate this
    /// read-only listing; such ambiguity must never authorize a write.
    pub(super) fn reject_existing_portable_collision(
        &self, relative: &SyncRelativePath,
    ) -> Result<(), VaultPortError> {
        let target = self.root_path.join(relative.as_str());
        let parent = target.parent().ok_or(VaultPortError::UnsafePath)?;
        let prefix = relative.as_str().rsplit_once('/')
            .map(|(directory, _)| format!("{directory}/"))
            .unwrap_or_default();
        let expected = relative.collision_key();
        for entry in fs::read_dir(parent)
            .map_err(|error| VaultPortError::Io(error.to_string()))?
        {
            let entry = entry.map_err(|error| VaultPortError::Io(error.to_string()))?;
            let name = entry.file_name().into_string()
                .map_err(|_| VaultPortError::UnsafePath)?;
            let observed = SyncRelativePath::parse(&format!("{prefix}{name}"))
                .map_err(|_| VaultPortError::UnsafePath)?;
            if observed.collision_key() == expected {
                return Err(VaultPortError::DestinationExists);
            }
        }
        Ok(())
    }
}
