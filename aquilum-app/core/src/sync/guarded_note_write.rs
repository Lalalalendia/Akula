//! Opt-in, registered-local-note cooperative writer. Ordinary editor saves
//! are NOT routed here: shared OS locks only serialize participating Cores.
//! This is NOT an S3 overwrite/delete permission or a hostile-writer-proof gate.

use super::filegate_custody_identity::SqliteCustodyIdentityStore;
use super::{filegate_lock_custody, resolve_no_symlinks, RegisteredReadAdmission, SyncRelativePath, VaultId};
use crate::app_core::{Core, CoreEvent};
use crate::history::service::HistoryService;
use crate::files::error::FileCommandError;
use crate::files::gate::{self, CheckedHistoryError, NoteHistoryChanged, NoteHistorySaveFailed};
use crate::files::models::FileWriteResult;
use crate::history::Source;
use crate::search::paths::is_note;
use std::fs;
use std::path::{Path, PathBuf};

const MAX_NOTE_BYTES: usize = 32 * 1024 * 1024;

/// P0g-3c: a non-Clone lexical capability minted ONLY inside the held
/// external OS-custody callback, for the exact registered Core and checked
/// note pathname. It is not an OS lock handle or remote baseline authority.
/// Borrowed Core/path references keep the capability scoped to that writer.
pub(crate) struct HeldCustodyHistoryPermit<'a> {
    core: &'a Core,
    note: &'a Path,
}

impl HeldCustodyHistoryPermit<'_> {
    /// Check before the File Gate primary mutation, not only after the write.
    pub(crate) fn binds_core_and_note(&self, core: &Core, note: &Path) -> bool {
        std::ptr::eq(self.core, core) && self.note == note
    }

    /// Check again inside HistoryService before any history-store mutation.
    pub(crate) fn binds_history_and_note(
        &self,
        history: &HistoryService,
        note: &Path,
    ) -> bool {
        std::ptr::eq(&self.core.history, history) && self.note == note
    }
}

/// Denied means neither preparation nor the primary writer was entered.
/// NeedsReview means durable preparation, bytes or history might have changed,
/// including an OS-lock/custody post-check failure. Never retry automatically.
#[derive(Debug)]
pub(crate) enum GuardedNoteWriteError {
    Denied(String),
    NeedsReview(String),
}

fn deny(why: impl Into<String>) -> FileCommandError {
    FileCommandError::Task { message: why.into() }
}

/// Resolve an EXISTING in-vault note. No create, rename, trash, unguarded
/// symlink/junction traversal, or hardlink alias can be admitted here.
/// These pathname checks do not defeat a malicious same-user race.
fn existing_note(
    root: &Path,
    relative: &SyncRelativePath,
    expected_hash: &str,
    content: &str,
) -> Result<PathBuf, FileCommandError> {
    if content.len() > MAX_NOTE_BYTES
        || expected_hash.len() != 64
        || !expected_hash.bytes().all(|byte| byte.is_ascii_hexdigit())
    {
        return Err(deny("cooperative note write requires bounded content and a BLAKE3 CAS hash"));
    }
    // HistoryService owns .aquilum below each vault, not the editor or a
    // remote revision. Windows casefolds this name; deny portable case
    // aliases and nested instances BEFORE resolving or opening any file.
    // An immutable path/lock check must never authorize writes into the
    // internal version store or its metadata.
    if relative.as_str().split('/').any(|part|
        part.eq_ignore_ascii_case(crate::history::AQUILUM_FOLDER))
    {
        return Err(deny("cooperative note write refuses the private .aquilum history namespace"));
    }
    let path = resolve_no_symlinks(root, relative)
        .map_err(|error| deny(format!("unsafe registered note path: {error:?}")))?;
    if !is_note(&path) {
        return Err(deny("cooperative write only supports existing Markdown/text notes"));
    }
    filegate_lock_custody::require_no_alias_ancestors(
        path.parent().ok_or_else(|| deny("missing note parent"))?,
    ).map_err(|error| deny(format!("aliased note ancestor: {error:?}")))?;
    let metadata = fs::symlink_metadata(&path)?;
    if !metadata.is_file() || metadata.file_type().is_symlink() {
        return Err(deny("cooperative note target is not a regular file"));
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        if metadata.nlink() != 1 {
            return Err(deny("hardlinked cooperative note is not allowed"));
        }
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        if metadata.file_attributes() & 0x0000_0400 != 0 {
            return Err(deny("reparse-point cooperative note is not allowed"));
        }
        let file = fs::File::open(&path)?;
        let (_, _, links) = super::pinned_windows::file_identity_with_links(&file)
            .map_err(|error| deny(format!("cannot identify note links: {error:?}")))?;
        if links != 1 {
            return Err(deny("hardlinked cooperative note is not allowed"));
        }
    }
    Ok(path)
}

/// A deliberately explicit internal bridge to the REAL Core File Gate and
/// HistoryService. Lock order:
///   external pinned OS lock -> Core File Gate -> release Core File Gate
///   -> HistoryService files/state -> release HistoryService -> OS lock.
/// The registered Core is taken from admission, never an unrelated Core.
/// This API only permits a CAS update of an existing note; it is not wired
/// to ordinary editor/UI or remote sync overwrite.
#[allow(dead_code)]
pub(crate) fn save_existing_note_under_custody(
    admission: &RegisteredReadAdmission<'_>,
    custody: &SqliteCustodyIdentityStore,
    vault_id: VaultId,
    custody_scope: &Path,
    relative: &SyncRelativePath,
    content: &str,
    expected_hash: &str,
    source: Source,
    version_name: Option<&str>,
) -> Result<FileWriteResult, GuardedNoteWriteError> {
    save_existing_note_with_checks_under_custody(
        admission, custody, vault_id, custody_scope, relative, content,
        expected_hash, source, version_name, || Ok(()), |_, _| Ok(()),
    )
}

/// Single cooperative OS lifetime for preparation, the existing File Gate
/// writer, HistoryService and postflight. `T` (for example, a reservation or
/// one-shot attempt observation) stays alive through postflight, cannot be
/// returned as a writer permit, and is dropped before custody is released.
///
/// Callbacks are trusted synchronous host code, NOT UI/plugin hooks. They
/// must not reacquire custody or issue UI notifications. File Gate keeps its
/// existing lock order and releases its mutex before HistoryService locks.
/// Preparation can commit durable evidence before returning an error: every
/// error after entering it is NeedsReview, even if primary bytes are intact.
/// Postflight runs only after successful primary AND history persistence.
///
/// This internal bridge does not validate a remote DAG, mint a native receipt,
/// change installed-host policy or commit a Sync baseline. Its Ok is only the
/// existing local FileWriteResult, not an S3 apply acknowledgement.
#[allow(dead_code)]
pub(crate) fn save_existing_note_with_checks_under_custody<T>(
    admission: &RegisteredReadAdmission<'_>,
    custody: &SqliteCustodyIdentityStore,
    vault_id: VaultId,
    custody_scope: &Path,
    relative: &SyncRelativePath,
    content: &str,
    expected_hash: &str,
    source: Source,
    version_name: Option<&str>,
    prepare: impl FnOnce() -> Result<T, FileCommandError>,
    postflight: impl FnOnce(&T, &FileWriteResult) -> Result<(), FileCommandError>,
) -> Result<FileWriteResult, GuardedNoteWriteError> {
    save_existing_note_with_prewrite_under_custody(
        admission, custody, vault_id, custody_scope, relative, content,
        expected_hash, source, version_name, prepare, |_| Ok(()), postflight,
    )
}

/// P0g-3a: optional same-inode prepublication check, invoked inside the
/// existing File Gate mutex while the one external OS custody lifetime and
/// any retained DocumentHub reservation are still held. A rejection after
/// entering preparation is irreversibly NeedsReview, never retry/rollback.
/// This is a cooperative check, NOT an OS-level compare-and-swap or receipt.
#[allow(dead_code)]
pub(crate) fn save_existing_note_with_prewrite_under_custody<T>(
    admission: &RegisteredReadAdmission<'_>,
    custody: &SqliteCustodyIdentityStore,
    vault_id: VaultId,
    custody_scope: &Path,
    relative: &SyncRelativePath,
    content: &str,
    expected_hash: &str,
    source: Source,
    version_name: Option<&str>,
    prepare: impl FnOnce() -> Result<T, FileCommandError>,
    prewrite: impl FnOnce(&T) -> Result<(), FileCommandError>,
    postflight: impl FnOnce(&T, &FileWriteResult) -> Result<(), FileCommandError>,
) -> Result<FileWriteResult, GuardedNoteWriteError> {
    let core = admission.registered_core();
    let target = admission.registered_root_path().join(relative.as_str());
    let mut entered = false;
    let mut history_changed = false;
    let outcome = custody.with_cooperative_writer_lifetime(
        admission, vault_id, custody_scope, || {
            let checked = existing_note(
                admission.registered_root_path(), relative, expected_hash, content,
            ).map_err(CheckedHistoryError::Primary)?;
            entered = true;
            let prepared = prepare().map_err(CheckedHistoryError::Primary)?;
            let permit = HeldCustodyHistoryPermit {
                core,
                note: &checked,
            };
            let (result, changed) = gate::write_checked_history_with_prewrite(
                &permit, core, &checked, content, expected_hash, source, version_name,
                || prewrite(&prepared),
            )?;
            history_changed = changed;
            postflight(&prepared, &result).map_err(CheckedHistoryError::Primary)?;
            Ok(result)
        },
    );

    // No callback into the UI/search service while the OS lock is held.
    // Completed history must be announced even if a later postflight fails.
    if entered {
        core.search.notify_content_path(target.clone());
    }
    if history_changed {
        core.emit(CoreEvent::NoteHistoryChanged(NoteHistoryChanged {
            path: target.to_string_lossy().into_owned(),
        }));
    }
    match outcome {
        Ok(Ok(result)) => Ok(result),
        Ok(Err(error)) => {
            if let CheckedHistoryError::History(failure) = &error {
                core.emit(CoreEvent::NoteHistorySaveFailed(NoteHistorySaveFailed {
                    path: target.to_string_lossy().into_owned(),
                    action: failure.action.to_owned(),
                    message: failure.message.clone(),
                }));
            }
            let message = format!("{error:?}");
            if entered {
                Err(GuardedNoteWriteError::NeedsReview(message))
            } else {
                Err(GuardedNoteWriteError::Denied(message))
            }
        }
        Err(error) if entered => Err(GuardedNoteWriteError::NeedsReview(format!("{error:?}"))),
        Err(error) => Err(GuardedNoteWriteError::Denied(format!("{error:?}"))),
    }
}


/// Point-in-time observation from the one File Gate primary writer and an
/// immutable external HistoryService CreateNew. Does not attest primary inode,
/// fsync of all history ancestors, process restart, native receipt or S3 apply.
#[must_use = "strict history witness cannot be promoted into an S3 acknowledgement"]
#[derive(Debug)]
pub(crate) struct TransientStrictHistoryObservation {
    pub(crate) primary: FileWriteResult,
    pub(crate) history: crate::history::service::VerifiedHistoryVersion,
}

/// P0g-3d-03: opt-in bridge which preserves the existing lock lifetime,
/// editor reservation, one primary publisher and postflight semantics, while
/// demanding the typed strict HistoryService witness instead of a bool.
///
/// A genuine point-in-time immutable snapshot must be observed under the
/// locked Core/HistoryService. Any failure after entering preparation is
/// NeedsReview and never authorizes replay of a one-shot V7 attempt.
/// This method is deliberately not connected to any production S3 executor.
#[allow(dead_code)]
pub(crate) fn save_existing_note_with_prewrite_strict_history_under_custody<T>(
    admission: &RegisteredReadAdmission<'_>,
    custody: &SqliteCustodyIdentityStore,
    vault_id: VaultId,
    custody_scope: &Path,
    relative: &SyncRelativePath,
    content: &str,
    expected_hash: &str,
    source: Source,
    version_name: Option<&str>,
    prepare: impl FnOnce() -> Result<T, FileCommandError>,
    prewrite: impl FnOnce(&T) -> Result<(), FileCommandError>,
    postflight: impl FnOnce(
        &T, &FileWriteResult, &crate::history::service::VerifiedHistoryVersion,
    ) -> Result<(), FileCommandError>,
) -> Result<TransientStrictHistoryObservation, GuardedNoteWriteError> {
    // Refuse an impossible strict history receipt before admission/claim
    // preparation and before entering any mutating File Gate operation.
    if source != Source::External || content.len() > MAX_NOTE_BYTES {
        return Err(GuardedNoteWriteError::Denied(
            "strict history witness requires bounded Source::External".into(),
        ));
    }
    let core = admission.registered_core();
    let target = admission.registered_root_path().join(relative.as_str());
    let mut entered = false;
    let mut history_changed = false;
    let outcome = custody.with_cooperative_writer_lifetime(
        admission, vault_id, custody_scope, || {
            let checked = existing_note(
                admission.registered_root_path(), relative, expected_hash, content,
            ).map_err(CheckedHistoryError::Primary)?;
            entered = true;
            let prepared = prepare().map_err(CheckedHistoryError::Primary)?;
            let permit = HeldCustodyHistoryPermit {
                core,
                note: &checked,
            };
            let (primary, history) = gate::write_checked_history_with_prewrite_verified(
                &permit, core, &checked, content, expected_hash, source, version_name,
                || prewrite(&prepared),
            )?;
            history_changed = true;
            // Strict version metadata must be visible to postflight under the
            // original pinned OS custody. Not a durability or remote apply gate.
            postflight(&prepared, &primary, &history)
                .map_err(CheckedHistoryError::Primary)?;
            Ok(TransientStrictHistoryObservation { primary, history })
        },
    );
    // Never notify UI or search while holding external OS custody.
    if entered {
        core.search.notify_content_path(target.clone());
    }
    if history_changed {
        core.emit(CoreEvent::NoteHistoryChanged(NoteHistoryChanged {
            path: target.to_string_lossy().into_owned(),
        }));
    }
    match outcome {
        Ok(Ok(observation)) => Ok(observation),
        Ok(Err(error)) => {
            if let CheckedHistoryError::History(failure) = &error {
                core.emit(CoreEvent::NoteHistorySaveFailed(NoteHistorySaveFailed {
                    path: target.to_string_lossy().into_owned(),
                    action: failure.action.to_owned(),
                    message: failure.message.clone(),
                }));
            }
            let message = format!("{error:?}");
            if entered {
                Err(GuardedNoteWriteError::NeedsReview(message))
            } else {
                Err(GuardedNoteWriteError::Denied(message))
            }
        }
        Err(error) if entered => Err(GuardedNoteWriteError::NeedsReview(format!("{error:?}"))),
        Err(error) => Err(GuardedNoteWriteError::Denied(format!("{error:?}"))),
    }
}

#[cfg(test)]
mod tests {
    include!("guarded_note_write/tests/inline_tests.rs");

    #[path = "guarded_strict_history_tests.rs"]
    mod strict_history;

    #[path = "guarded_note_transaction_tests.rs"]
    mod transaction;
}
