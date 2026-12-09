//! History save and cold-read phases. The caller retains both history locks.
use super::*;
use std::io::Read;

pub(super) fn require_strict_snapshot(require_verified_version: bool, write: &NoteWrite<'_>, plan: &MilestonePlan<'_>) -> Result<(), HistorySaveFailure> {
    // A strict receipt request must not mutate history then announce
    // refusal. Quiet, label-only, revert and mutable latest-version
    // coalescing are rejected BEFORE *any* history-store filesystem write.
    // Existing non-strict editor/host APIs retain their legacy semantics.
    if require_verified_version {
        const MAX_RECEIPT_HISTORY_BYTES: usize = 32 * 1024 * 1024;
        // A Source::Me snapshot could later be coalesced in-place by
        // the ordinary editor, invalidating a claimed immutable ID.
        // The S3 path is external by definition and must never mint
        // history evidence through a mutable local-typing milestone.
        if write.text.len() > MAX_RECEIPT_HISTORY_BYTES
            || write.source != Source::External
            || !matches!(plan, MilestonePlan::CreateNew { .. })
        {
            return Err(HistorySaveFailure::new(
                "history version proof",
                "strict evidence requires bounded external CreateNew snapshot",
            ));
        }
    }
    Ok(())
}

pub(super) fn locate_save_target(state: &mut HistoryFilesStateGuard<'_>, roots: Roots<'_>, note: &Path, require_verified_version: bool) -> Result<Option<Located>, HistorySaveFailure> {
    let Some(located) = locate(state, roots, note) else {
        return if require_verified_version || state.roots.iter()
            .any(|root| strip_root(root, note).is_some())
        {
            Err(HistorySaveFailure::new(
                "history owner", "registered note has unsafe or ambiguous version history",
            ))
        } else {
            Ok(None)
        };
    };
    if history_blocked(state, &located) {
        return Err(HistorySaveFailure::new("history relocation pending", "pending or unreadable version-transfer intent; history write refused"));
    }
    if !allowed_history_directory(&located.vault, &located.dir) {
        return Err(HistorySaveFailure::new("history path", "unsafe history directory"));
    }
    Ok(Some(located))
}

pub(super) fn locate_cold_note(state: &mut HistoryFilesStateGuard<'_>, roots: Roots<'_>, note: &Path) -> Result<Located, HistorySaveFailure> {
    // Cold-read authority uses CURRENT host registration, not previously
    // cached roots retained by an earlier call to locate().
    let active_roots=roots();
    if active_roots.iter().filter(|root|
        relative_inside(root,note).is_some()
    ).count()!=1 {
        return Err(HistorySaveFailure::new(
            "cold history location", "note not in exactly one active root",
        ));
    }
    state.roots=active_roots.clone();
    let located = locate(state, &||active_roots.clone(), note)
        .ok_or_else(||HistorySaveFailure::new(
            "cold history location", "note outside registered roots",
        ))?;
    if history_blocked(state, &located)
        || !allowed_history_directory(&located.vault, &located.dir)
    {
        return Err(HistorySaveFailure::new(
            "cold history location", "unsafe or blocked history directory",
        ));
    }
    Ok(located)
}

fn checked_cold_history_name(name: &Path) -> Result<fs::Metadata, HistorySaveFailure> {
    let named = fs::symlink_metadata(name).map_err(|e|
        HistorySaveFailure::new("cold history metadata", e)
    )?;
    if !named.is_file() || named.file_type().is_symlink() {
        return Err(HistorySaveFailure::new(
            "cold history file", "version is not a plain regular file",
        ));
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        if named.file_attributes() & 0x0000_0400 != 0 {
            return Err(HistorySaveFailure::new(
                "cold history file", "Windows reparse point refused",
            ));
        }
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        if named.nlink() != 1 {
            return Err(HistorySaveFailure::new(
                "cold history file", "hardlinked history version refused",
            ));
        }
    }
    Ok(named)
}

pub(super) fn read_cold_history_file(name: &Path, expected_hash: &str, expected_length: u64, limit: u64) -> Result<fs::File, HistorySaveFailure> {
    let _named = checked_cold_history_name(name)?;
    let mut file = fs::File::open(name).map_err(|e|
        HistorySaveFailure::new("cold history file open", e)
    )?;
    let before = file.metadata().map_err(|e|
        HistorySaveFailure::new("cold history file metadata", e)
    )?;
    if !before.is_file() || before.len() != expected_length {
        return Err(HistorySaveFailure::new(
            "cold history bytes", "wrong file type or length",
        ));
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        if (_named.dev(), _named.ino()) != (before.dev(), before.ino()) {
            return Err(HistorySaveFailure::new(
                "cold history file", "name and opened handle differ",
            ));
        }
    }
    let mut bytes=Vec::with_capacity(expected_length as usize);
    (&mut file).take(limit+1).read_to_end(&mut bytes).map_err(|e|
        HistorySaveFailure::new("cold history file read", e)
    )?;
    let after = file.metadata().map_err(|e|
        HistorySaveFailure::new("cold history file metadata", e)
    )?;
    if bytes.len() as u64 != expected_length
        || before.len()!=after.len()
        || std::str::from_utf8(&bytes).is_err()
        || blake3::hash(&bytes).to_hex().as_str() != expected_hash
    {
        return Err(HistorySaveFailure::new(
            "cold history bytes", "version bytes or digest changed",
        ));
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        if (before.dev(),before.ino())!=(after.dev(),after.ino()) {
            return Err(HistorySaveFailure::new(
                "cold history file", "opened handle identity changed",
            ));
        }
    }
    Ok(file)
}

impl HistoryService {
    pub(super) fn persist_history_plan(&self, dir: &Path, plan: MilestonePlan<'_>, write: &NoteWrite<'_>, versions: &[store::VersionFile], last_edit: &mut Option<SystemTime>, now: SystemTime) -> Result<HistorySaveEffect, HistorySaveFailure> {
        match plan {
            MilestonePlan::Quiet => Ok(HistorySaveEffect::NoChange),
            MilestonePlan::Skip => match (write.name, versions.last()) {
                (Some(name), Some(latest)) => {
                    self.write_name(dir, &latest.id, name, now)
                        .map_err(|error| HistorySaveFailure::new("write version name", error))?;
                    Ok(HistorySaveEffect::LabelOnly)
                }
                _ => Ok(HistorySaveEffect::NoChange),
            },
            MilestonePlan::RevertToPrevious { remove_id } => {
                let removed = self.remove_version_and_names(dir, &remove_id);
                // A later label deletion may fail after unlinking the
                // version. Keep coalescing state aligned with the disk.
                if !dir.join(&remove_id).exists() {
                    *last_edit = None;
                }
                removed.map_err(|error| HistorySaveFailure::new("remove version", error))?;
                Ok(HistorySaveEffect::Reverted)
            }
            MilestonePlan::UpdateLatest { id } => {
                self.update_version(dir, &id, write.text)
                    .map_err(|error| HistorySaveFailure::new("update version", error))?;
                *last_edit = Some(now);
                if let Some(name) = write.name {
                    self.write_name(dir, &id, name, now)
                        .map_err(|error| HistorySaveFailure::new("write version name", error))?;
                }
                Ok(HistorySaveEffect::Updated)
            }
            MilestonePlan::CreateNew { baseline, snapshot } => {
                self.persist_new_history_version(dir, baseline, snapshot, write, last_edit, now)
            }
        }
    }

    fn persist_new_history_version(&self, dir: &Path, baseline: Option<milestone::Snapshot<'_>>, snapshot: milestone::Snapshot<'_>, write: &NoteWrite<'_>, last_edit: &mut Option<SystemTime>, now: SystemTime) -> Result<HistorySaveEffect, HistorySaveFailure> {
        if let Some(baseline) = baseline {
            self.write_version(dir, &baseline)
                .map_err(|error| HistorySaveFailure::new("write baseline", error))?;
        }
        let path = self
            .write_version(dir, &snapshot)
            .map_err(|error| HistorySaveFailure::new("write version", error))?;
        *last_edit = Some(now);
        if let (Some(name), Some(id)) = (
            write.name,
            path.file_name().and_then(|file| file.to_str()),
        ) {
            self.write_name(dir, id, name, now)
                .map_err(|error| HistorySaveFailure::new("write version name", error))?;
        }
        let id = path.file_name()
            .and_then(|component| component.to_str())
            .ok_or_else(|| HistorySaveFailure::new(
                "history version identity", "written history ID not UTF-8",
            ))?.to_owned();
        Ok(HistorySaveEffect::Created(id))
    }

    pub(super) fn finish_history_save(dir: &Path, entry: &mut Note, write: NoteWrite<'_>, outcome: Result<HistorySaveEffect, HistorySaveFailure>, require_verified_version: bool, quiet: bool, versions_empty: bool) -> Result<HistorySaveOutcome, HistorySaveFailure> {
        match outcome {
            Ok(effect) => {
                // This check stays INSIDE PROCESS_HISTORY_FILES and the
                // HistoryService state lock, never a later page() observation.
                // Re-read the exact version created/updated by this call.
                let verified_version = if require_verified_version {
                    let id = effect.candidate_version().ok_or_else(|| {
                        HistorySaveFailure::new(
                            "history version proof",
                            "no new or updated snapshot to attest",
                        )
                    })?;
                    Some(Self::verify_history_version(
                        dir, id, write.text, write.hash,
                    )?)
                } else {
                    None
                };
                // A quiet reader update must not discard a failed baseline
                // awaiting the next real save.
                if !quiet || entry.pending_before.is_none() {
                    entry.written_hash = Some(write.hash.to_owned());
                    entry.pending_before = None;
                }
                Ok(HistorySaveOutcome { effect, verified_version })
            }
            Err(error) => {
                if versions_empty && entry.pending_before.is_none() {
                    entry.pending_before = write.disk_before;
                }
                Err(error)
            }
        }
    }
}
