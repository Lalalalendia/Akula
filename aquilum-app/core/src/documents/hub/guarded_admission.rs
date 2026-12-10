use super::*;

impl DocumentHub {
    /// Any ordinary Core File Gate mutation must refuse while at least one
    /// workspace has been explicitly enrolled, INCLUDING after Core restart.
    /// Until all mutation types have their own OS-locked admission, the
    /// conservative policy pauses ALL ordinary File Gate writes in this Core,
    /// including other workspace roots. Read-only inspection remains possible.
    pub(crate) fn requires_guarded_participant_hold(&self) -> bool {
        self.guarded_participant_hold.load(Ordering::Acquire)
    }

    /// Shared with this Core's HistoryService so public direct metadata,
    /// relocation and retention writes cannot bypass the participant HOLD.
    /// The flag changes to true before a participant is committed to appdata.
    pub(crate) fn guarded_history_policy(&self) -> Arc<AtomicBool> {
        Arc::clone(&self.guarded_participant_hold)
    }

    /// Called only AFTER verifying a registered S3 profile and pinned custody,
    /// and BEFORE exposing a writer route. Insert-only FULL-synced appdata
    /// state; this marker survives Core destruction and reopens. No expiry,
    /// auto-clear or silently different VaultId/OS lock is permitted.
    pub(crate) fn enroll_guarded_participant(
        &self, root: &Path, vault_id: &str,
        profile_db: &Path, custody_db: &Path, custody_scope: &Path,
    ) -> Result<(), crate::files::error::FileCommandError> {
        use crate::files::error::FileCommandError;
        let deny = |message: String| FileCommandError::Task { message };
        let to_str = |path: &Path| path.to_str()
            .map(str::to_owned)
            .ok_or_else(|| deny("participant path has invalid Unicode".into()));
        let participant = GuardedParticipant {
            root: to_str(root)?, vault_id: vault_id.to_owned(),
            profile_db: to_str(profile_db)?,
            custody_db: to_str(custody_db)?,
            custody_scope: to_str(custody_scope)?,
        };
        // Set process-local HOLD *before* committing. If the write fails,
        // the current Core must not fall back to an ordinary mutation.
        self.guarded_participant_hold.store(true, Ordering::Release);
        let store = self.store.lock()
            .map_err(|_| deny("participant appdata SQLite mutex poisoned".into()))?;
        let store = store.as_ref()
            .ok_or_else(|| deny("participant appdata SQLite unavailable".into()))?;
        store.enroll_guarded_participant(&participant)
            .map_err(|error| deny(format!("participant registration unavailable/conflicting: {error}")))
    }

    /// Reserve an editor-closed document identity for a future sync File Gate
    /// critical section. Admission refuses any open session, including one
    /// that appears clean, as its UI may still have unsubmitted keystrokes.
    ///
    /// Lock order is always sessions -> sync_reservations, including in open().
    /// The reservation alone is NOT permission to access local files.
    pub fn reserve_sync_closed_document(
        &self,
        path: &Path,
    ) -> Result<SyncReservation<'_>, SyncAdmissionError> {
        let key = sync_admission_key(path);
        let sessions = self.sessions.lock()
            .map_err(|_| SyncAdmissionError::LockUnavailable)?;
        if sessions.values().any(|entry| sync_admission_key(&entry.path) == key) {
            return Err(SyncAdmissionError::DocumentOpen);
        }
        let mut reservations = self.sync_reservations.lock()
            .map_err(|_| SyncAdmissionError::LockUnavailable)?;
        if !reservations.insert(key.clone()) {
            return Err(SyncAdmissionError::AlreadyReserved);
        }
        drop(reservations);
        drop(sessions);
        Ok(SyncReservation { hub: self, key })
    }

    /// Explicitly prepare restart-durable prewrite evidence for one already
    /// verified, registered root. The caller must arm this BEFORE activating
    /// any File Gate guarded-editor route. The method is deliberately internal
    /// and does not grant OS-lock ownership or S3 write authority.
    #[allow(dead_code)]
    pub(crate) fn arm_durable_intents_for_root(&self, root: &Path)
        -> Result<(), crate::files::error::FileCommandError>
    {
        use crate::files::error::FileCommandError;
        let refused = |message: String| FileCommandError::Task { message };
        let physical = std::fs::canonicalize(root)
            .map_err(|error| refused(format!("cannot pin durable editor root: {error}")))?;
        if !physical.is_dir() || std::fs::symlink_metadata(root)
            .map_err(|error| refused(format!("unsafe durable editor root: {error}")))?
            .file_type().is_symlink()
        {
            return Err(refused("durable editor registration requires a real directory".into()));
        }
        // Do not arm a root while DocumentHub already holds live editor
        // sessions or unsent CRDT buffers there. Keep sessions locked through
        // registering the root, preserving sessions -> store -> roots order.
        // A future host must additionally quiesce standalone/native writers
        // before enabling its File Gate guarded route.
        let sessions = self.sessions.lock()
            .map_err(|_| refused("document sessions lock poisoned".into()))?;
        if sessions.values().any(|entry| {
            entry.path.starts_with(&physical) || std::fs::canonicalize(&entry.path)
                .is_ok_and(|note| note.starts_with(&physical))
        }) {
            return Err(refused("cannot arm durable editor while its documents are open".into()));
        }
        {
            let store = self.store.lock()
                .map_err(|_| refused("document store lock poisoned".into()))?;
            let store = store.as_ref()
                .ok_or_else(|| refused("document app-data SQLite unavailable".into()))?;
            // Prove the v2 durable intent table is readable before arming.
            store.write_intent("__akula_durable_store_probe__")
                .map_err(|error| refused(format!("document durable intent store unavailable: {error}")))?;
        }
        let mut roots = self.guarded_write_roots.lock()
            .map_err(|_| refused("document durable root registry poisoned".into()))?;
        if roots.iter().any(|other| other == &physical) { return Ok(()); }
        if roots.iter().any(|other|
            other.starts_with(&physical) || physical.starts_with(other))
        {
            return Err(refused("nested durable editor roots have ambiguous ownership".into()));
        }
        roots.push(physical);
        Ok(())
    }

    /// Before ANY guarded File Gate writer enters its OS-lock critical
    /// section, demand a matching app-data pre-publication record written by
    /// DocumentSession. A direct native Note::save / MCP File Gate caller has
    /// no such receipt and is denied, never silently downgraded to unguarded
    /// I/O. Lock acquisition is short and does not outlive this check.
    pub(crate) fn require_matching_durable_intent(
        &self, path: &Path, base_hash: &str, proposed_hash: &str,
    ) -> Result<(), crate::files::error::FileCommandError> {
        use crate::files::error::FileCommandError;
        let deny = |message: String| FileCommandError::Task { message };
        let physical = std::fs::canonicalize(path).ok();
        let armed = {
            let roots = self.guarded_write_roots.lock()
                .map_err(|_| deny("guarded document roots registry poisoned".into()))?;
            roots.iter().any(|root| {
                path.starts_with(root) || physical.as_ref()
                    .is_some_and(|resolved| resolved.starts_with(root))
            })
        };
        if !armed {
            return Err(deny("guarded file writer has no durable DocumentHub root admission".into()));
        }
        let key = identity(path);
        let store = self.store.lock()
            .map_err(|_| deny("guarded document intent store lock poisoned".into()))?;
        let store = store.as_ref()
            .ok_or_else(|| deny("guarded document SQLite store unavailable".into()))?;
        let recorded = store.write_intent(&key)
            .map_err(|error| deny(format!("guarded document intent unreadable: {error}")))?;
        if recorded.as_ref().is_some_and(|intent| {
            intent.base_hash == base_hash && intent.proposed_hash == proposed_hash
        }) {
            Ok(())
        } else {
            Err(deny("guarded File Gate requires matching durable prewrite intent".into()))
        }
    }

    /// Unit-test fixture writer; real sessions record the prewrite intent
    /// BEFORE calling File Gate and retire it only after confirmed metadata.
    #[cfg(test)]
    pub(crate) fn test_seed_guarded_intent(&self, core: &Core, path: &Path, base: &str, body: &str) {
        let store = self.store.lock().unwrap();
        let proposed = crate::files::document::hash_bytes(body.as_bytes());
        store.as_ref().unwrap()
            .begin_write_intent(&identity(path), base, &proposed).unwrap();
        #[cfg(feature = "sync-s3")]
        crate::sync::guarded_editor::arm_live_document_attempt(
            core.guarded_instance_nonce, path, base, &proposed,
        ).unwrap();
    }

    #[cfg(test)]
    pub(crate) fn test_confirm_guarded_intent(&self, path: &Path, base: &str, body: &str) {
        let store = self.store.lock().unwrap();
        store.as_ref().unwrap()
            .complete_write_intent(&identity(path), base,
                &crate::files::document::hash_bytes(body.as_bytes())).unwrap();
    }
}
