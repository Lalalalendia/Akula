//! History snapshot planning, persistence and exact-version verification.
use super::*;
use super::super::milestone::{Before, Incoming, Recorded};
use crate::files::document::read_text;

impl HistoryService {
    pub fn disk_before(
        &self,
        note: &Path,
        expected_hash: Option<&str>,
    ) -> Option<(String, SystemTime)> {
        let key = identity(note);
        let known = self.lock().notes.get(&key).is_some_and(|state| {
            expected_hash.is_some() && state.written_hash.as_deref() == expected_hash
        });
        if known {
            return None;
        }
        let text = read_text(note).ok()?;
        let at = fs::metadata(note)
            .and_then(|metadata| metadata.modified())
            .unwrap_or_else(|_| SystemTime::now());
        Some((text, at))
    }

    /// Legacy bool wrapper. File Gate uses try_saved so it can propagate
    /// a history-specific failure without retracting the primary note save.
    pub fn saved(&self, roots: Roots<'_>, note: &Path, write: NoteWrite<'_>) -> bool {
        match self.try_saved(roots, note, write) {
            Ok(changed) => changed,
            Err(error) => {
                report(note, "не сохранена версия", &error.to_string());
                false
            }
        }
    }

    /// Ok(true) requires a persisted history change; Ok(false) means no change
    /// was required. Err means planned history persistence was incomplete.
    pub fn try_saved(
        &self,
        roots: Roots<'_>,
        note: &Path,
        write: NoteWrite<'_>,
    ) -> Result<bool, HistorySaveFailure> {
        if self.denies_unverified_history_writes() {
            return Err(HistorySaveFailure::new(
                "guarded history HOLD",
                "direct history save lacks pinned S3 custody",
            ));
        }
        self.try_saved_impl(roots, note, write, false, false)
            .map(|outcome| outcome.changed())
    }

    /// A host-bound ordinary File Gate note write is admitted only while the
    /// same physical Core holds the installer-wide unenrolled SQLite epoch.
    /// No direct history caller can construct this lexical capability.
    #[cfg(feature = "host-custody")]
    pub(crate) fn try_saved_with_host_epoch(
        &self,
        permit: &crate::app_core::HostUnenrolledEpochPermit<'_>,
        roots: Roots<'_>,
        note: &Path,
        write: NoteWrite<'_>,
    ) -> Result<bool, HistorySaveFailure> {
        if !permit.binds_history(self) {
            return Err(HistorySaveFailure::new("host history epoch", "wrong Core owner"));
        }
        self.try_saved_impl(roots, note, write, true, false)
            .map(|outcome| outcome.changed())
    }

    /// Narrow checked File Gate exception. The sealed token can be created
    /// only by the sync wrapper, while inside its physically held OS lock.
    /// No direct Core/host caller can construct that token.
    pub(crate) fn try_saved_with_custody(
        &self,
        permit: &crate::sync::guarded_note_write::HeldCustodyHistoryPermit<'_>,
        roots: Roots<'_>,
        note: &Path,
        write: NoteWrite<'_>,
    ) -> Result<bool, HistorySaveFailure> {
        if !permit.binds_history_and_note(self, note) {
            return Err(HistorySaveFailure::new(
                "custody history owner", "wrong Core/HistoryService or note",
            ));
        }
        self.try_saved_impl(roots, note, write, true, false)
            .map(|outcome| outcome.changed())
    }

    /// Strict internal history-version proof for a future protected receipt.
    /// The sealed custody token must originate from the guarded File Gate.
    /// No proof is returned for quiet, label-only, revert, coalesced update,
    /// missing history location or failed byte-for-byte readback.
    /// A coalesced latest version is MUTABLE and cannot serve as an immutable
    /// history identity for a future native publication receipt.
    /// This does not provide the OS file/directory durability evidence.
    #[allow(dead_code)]
    pub(crate) fn try_saved_with_custody_verified_version(
        &self,
        permit: &crate::sync::guarded_note_write::HeldCustodyHistoryPermit<'_>,
        roots: Roots<'_>,
        note: &Path,
        write: NoteWrite<'_>,
    ) -> Result<VerifiedHistoryVersion, HistorySaveFailure> {
        if !permit.binds_history_and_note(self, note) {
            return Err(HistorySaveFailure::new(
                "custody history owner", "wrong Core/HistoryService or note",
            ));
        }
        self.try_saved_impl(roots, note, write, true, true)?
            .verified_version
            .ok_or_else(|| HistorySaveFailure::new(
                "history version proof", "snapshot verification was unavailable",
            ))
    }

    pub(super) fn try_saved_impl(
        &self,
        roots: Roots<'_>,
        note: &Path,
        write: NoteWrite<'_>,
        custody_verified: bool,
        require_verified_version: bool,
    ) -> Result<HistorySaveOutcome, HistorySaveFailure> {
        #[cfg(feature = "save-stage-probe")]
        let profile_start = std::time::Instant::now();
        let now = SystemTime::now();
        let Some(mut state) = self.files_lock() else {
            return Err(HistorySaveFailure::new("history lock", "poisoned"));
        };
        #[cfg(feature = "save-stage-probe")]
        let profile_locked = profile_start.elapsed();
        // Check again AFTER PROCESS_HISTORY_FILES: activation takes that same
        // mutex while publishing its durable HOLD. A direct writer that saw
        // a false flag before waiting cannot publish history after enrollment.
        if !custody_verified && self.denies_unverified_history_writes() {
            return Err(HistorySaveFailure::new(
                "guarded history HOLD",
                "participant enrollment occurred before history mutation",
            ));
        }
        let Some(located) = save_steps::locate_save_target(&mut state, roots, note, require_verified_version)? else {
            return Ok(HistorySaveOutcome::unchanged());
        };
        let entry = state
            .notes
            .entry(located.key)
            .or_insert_with(|| Note::open(located.dir.clone()));

        let versions = store::versions(&located.dir);
        let names = store::names(&located.dir);
        let latest_text = versions.last().and_then(|v| store::read_version(&located.dir, v));
        let previous_text = (versions.len() >= 2)
            .then(|| store::read_version(&located.dir, &versions[versions.len() - 2]))
            .flatten();
        #[cfg(feature = "save-stage-probe")]
        let profile_loaded = profile_start.elapsed();
        let disk = entry
            .pending_before
            .as_ref()
            .or(write.disk_before.as_ref())
            .map(|(text, at)| Before { text, at: *at });

        let plan = milestone::plan(
            &self.device,
            &Incoming {
                source: write.source,
                text: write.text,
                disk_before: disk.as_ref(),
            },
            &Recorded {
                versions: &versions,
                names: &names,
                latest_text: latest_text.as_deref(),
                previous_text: previous_text.as_deref(),
                last_edit: entry.last_edit,
            },
            now,
        );
        #[cfg(feature = "save-stage-probe")]
        let profile_planned = profile_start.elapsed();
        save_steps::require_strict_snapshot(require_verified_version, &write, &plan)?;
        let quiet = matches!(&plan, MilestonePlan::Quiet);
        let dir = &located.dir;
        let outcome = self.persist_history_plan(dir, plan, &write, &versions, &mut entry.last_edit, now);
        #[cfg(feature = "save-stage-probe")]
        {
            let profile_done = profile_start.elapsed();
            let ms = |duration: std::time::Duration| duration.as_secs_f64() * 1000.0;
            eprintln!(
                "AKULA_SAVE_HISTORY lock_ms={:.4} inspect_ms={:.4} plan_ms={:.4} persistence_ms={:.4} total_ms={:.4} versions={} ok={}",
                ms(profile_locked),
                ms(profile_loaded - profile_locked),
                ms(profile_planned - profile_loaded),
                ms(profile_done - profile_planned),
                ms(profile_done),
                versions.len(),
                u8::from(outcome.is_ok()),
            );
        }
        Self::finish_history_save(dir, entry, write, outcome, require_verified_version, quiet, versions.is_empty())
    }

    /// Read back only the precise file ID returned by this mutation. The
    /// ordinary history API deliberately skips this expensive validation.
    /// It is not proof against hostile same-UID substitution after unlock.
    pub(super) fn verify_history_version(
        dir: &Path,
        id: &str,
        expected: &str,
        expected_hash: &str,
    ) -> Result<VerifiedHistoryVersion, HistorySaveFailure> {
        use std::io::Read;
        const MAX_RECEIPT_HISTORY_BYTES: u64 = 32 * 1024 * 1024;
        let path = dir.join(id);
        let named = fs::symlink_metadata(&path).map_err(|e|
            HistorySaveFailure::new("history metadata", e)
        )?;
        if !named.is_file() || named.file_type().is_symlink() {
            return Err(HistorySaveFailure::new(
                "history version proof", "history version is an alias or non-file",
            ));
        }
        #[cfg(unix)]
        {
            use std::os::unix::fs::MetadataExt;
            if named.nlink() != 1 {
                return Err(HistorySaveFailure::new(
                    "history version proof", "hardlinked history version",
                ));
            }
        }
        let mut file = fs::File::open(&path).map_err(|e|
            HistorySaveFailure::new("history readback", e)
        )?;
        let before = file.metadata().map_err(|e|
            HistorySaveFailure::new("history metadata", e)
        )?;
        if !before.is_file()
            || before.len() > MAX_RECEIPT_HISTORY_BYTES
            || before.len() != expected.len() as u64
        {
            return Err(HistorySaveFailure::new(
                "history version proof", "invalid history size or file type",
            ));
        }
        // Bound the READ itself, not just the initial metadata. Another
        // process may grow this pathname while it is being consumed.
        let mut bytes = Vec::with_capacity(expected.len());
        (&mut file).take(MAX_RECEIPT_HISTORY_BYTES + 1)
            .read_to_end(&mut bytes).map_err(|e|
                HistorySaveFailure::new("history readback", e)
            )?;
        let after = file.metadata().map_err(|e|
            HistorySaveFailure::new("history metadata", e)
        )?;
        let digest = blake3::hash(&bytes).to_hex().to_string();
        if bytes.len() as u64 > MAX_RECEIPT_HISTORY_BYTES
            || bytes != expected.as_bytes()
            || digest != expected_hash
            || before.len() != after.len()
            || bytes.len() != expected.len()
        {
            return Err(HistorySaveFailure::new(
                "history version proof", "history contents differ after persistence",
            ));
        }
        Ok(VerifiedHistoryVersion {
            version_id: id.to_owned(),
            content_hash: digest,
            content_length: bytes.len(),
        })
    }

    pub(super) fn write_version(&self, dir: &Path, snapshot: &milestone::Snapshot<'_>) -> Result<PathBuf, FileCommandError> {
        #[cfg(test)]
        self.fail_if_requested(HistoryFault::CreateVersion)?;
        store::write_version(dir, &self.device, snapshot)
    }

    pub(super) fn update_version(&self, dir: &Path, id: &str, text: &str) -> Result<(), FileCommandError> {
        #[cfg(test)]
        self.fail_if_requested(HistoryFault::UpdateVersion)?;
        store::update_version_text(dir, id, text)
    }

    pub(super) fn remove_version_and_names(&self, dir: &Path, id: &str) -> Result<(), FileCommandError> {
        #[cfg(test)]
        self.fail_if_requested(HistoryFault::RemoveVersion)?;
        store::remove_version_and_names(dir, id)
    }

    pub(super) fn write_name(&self, dir: &Path, id: &str, name: &str, at: SystemTime) -> Result<(), FileCommandError> {
        #[cfg(test)]
        self.fail_if_requested(HistoryFault::NameVersion)?;
        store::write_name(dir, &self.device, id, name, at)
    }

    #[cfg(test)]
    pub(crate) fn fail_once(&self, fault: HistoryFault) {
        *self.next_fault.lock().unwrap() = Some(fault);
    }

    #[cfg(test)]
    fn fail_if_requested(&self, kind: HistoryFault) -> Result<(), FileCommandError> {
        let mut pending = self.next_fault.lock().unwrap();
        if *pending == Some(kind) {
            *pending = None;
            return Err(FileCommandError::Io {
                message: "injected history persistence failure".to_owned(),
            });
        }
        Ok(())
    }
}
