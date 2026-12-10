//! Explicit opt-in for routing the real File Gate/editor save through the
//! existing persisted S3 profile + custody OS lock. No automatic activation.
//! This is cooperative-process serialization, NOT a hostile-writer-proof
//! capability or sync overwrite/delete authorization. Other File Gate and
//! direct HistoryService mutation routes are still outside this first slice.

mod activation;

use super::filegate_custody_identity::SqliteCustodyIdentityStore;
use super::guarded_note_write::{save_existing_note_under_custody, GuardedNoteWriteError};
use super::profile_binding::{RegisteredS3Binding, SqliteRegisteredS3Bindings};
use super::{RegisteredReadAdmission, SyncRelativePath};
use crate::app_core::Core;
use crate::files::error::FileCommandError;
use crate::files::models::FileWriteResult;
use crate::history::Source;
use std::fs;
use std::path::{Path, PathBuf};

// A durable SQLite row alone is NOT write authority: after a process crash
// its old (base,new) digests can still match the physical file. Only the
// DocumentSession thread that *just* committed that row may attempt a guarded
// File Gate mutation. These permits never persist or survive restart.
#[derive(Debug)]
struct LiveDocumentAttempt {
    instance_id: uuid::Uuid,
    key: String,
    base_hash: String,
    proposed_hash: String,
}

thread_local! {
    static LIVE_DOCUMENT_ATTEMPT: std::cell::RefCell<Option<LiveDocumentAttempt>> =
        const { std::cell::RefCell::new(None) };
}

pub(crate) fn arm_live_document_attempt(
    instance_id: uuid::Uuid, path: &Path, base_hash: &str, proposed_hash: &str,
) -> Result<(), FileCommandError> {
    let key = crate::search::paths::identity(path);
    LIVE_DOCUMENT_ATTEMPT.with(|cell| {
        let mut live = cell.borrow_mut();
        if live.as_ref().is_some_and(|existing| existing.instance_id == instance_id) {
            return Err(refused("document thread already holds a native write attempt"));
        }
        // Discard an ephemeral ticket from a different Core constructed on
        // this thread. Its durable SQLite record is NOT cleared or reused.
        *live = Some(LiveDocumentAttempt {
            instance_id, key, base_hash: base_hash.to_owned(),
            proposed_hash: proposed_hash.to_owned(),
        });
        Ok(())
    })
}

fn live_attempt_matches(instance_id: uuid::Uuid, path: &Path, base_hash: &str, proposed_hash: &str) -> bool {
    let key = crate::search::paths::identity(path);
    LIVE_DOCUMENT_ATTEMPT.with(|cell| cell.borrow().as_ref().is_some_and(|live| {
        live.instance_id == instance_id && live.key.as_str() == key.as_str()
            && live.base_hash == base_hash && live.proposed_hash == proposed_hash
    }))
}

/// Drop on success, denial, panic or ambiguous HistoryService postflight:
/// there is NEVER a second File Gate attempt authorized by the same ticket.
struct ConsumeDocumentAttempt(String);
impl Drop for ConsumeDocumentAttempt {
    fn drop(&mut self) {
        LIVE_DOCUMENT_ATTEMPT.with(|cell| {
            let mut live = cell.borrow_mut();
            if live.as_ref().is_some_and(|attempt| attempt.key.as_str() == self.0.as_str()) {
                *live = None;
            }
        });
    }
}



#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct ActiveEditorGuard {
    root: PathBuf,
    profile_db: PathBuf,
    custody_db: PathBuf,
    scope: PathBuf,
    binding: RegisteredS3Binding,
}

fn refused(message: impl Into<String>) -> FileCommandError {
    FileCommandError::Task { message: message.into() }
}

fn existing_real_db(path: &Path) -> Result<PathBuf, FileCommandError> {
    let meta = fs::symlink_metadata(path)?;
    if !meta.is_file() || meta.file_type().is_symlink() {
        return Err(refused("cooperative editor activation requires existing regular SQLite databases"));
    }
    Ok(fs::canonicalize(path)?)
}

/// The host must explicitly activate this AFTER user-reviewed S3 profile
/// binding and separately provisioned physical custody identity. No S3 IO,
/// new OS lock object, rebind or file mutation occurs here. This is a runtime
/// flag, not persisted UI preference: hosts must review/revalidate on restart.
#[allow(dead_code)]
pub(crate) fn activate_registered_s3_editor(
    core: &Core,
    selected_root: &Path,
    profile_db: &Path,
    custody_db: &Path,
    custody_scope: &Path,
) -> Result<(), FileCommandError> {
    let admission = RegisteredReadAdmission::open(core, selected_root)
        .map_err(|error| refused(format!("unregistered editor workspace: {error:?}")))?;
    let profile_db = existing_real_db(profile_db)?;
    let custody_db = existing_real_db(custody_db)?;
    let profiles = SqliteRegisteredS3Bindings::open(&admission, &profile_db)
        .map_err(|error| refused(format!("invalid S3 binding database: {error:?}")))?;
    let binding = profiles.load_for_registered(&admission)
        .map_err(|error| refused(format!("S3 binding mismatch: {error:?}")))?
        .ok_or_else(|| refused("registered workspace has no bound S3 profile"))?;
    let custody = SqliteCustodyIdentityStore::open(&admission, &custody_db)
        .map_err(|error| refused(format!("invalid custody database: {error:?}")))?;
    let verified = custody.verify_registered_s3(&admission, &profiles, custody_scope)
        .map_err(|error| refused(format!("custody identity mismatch: {error:?}")))?;
    let config = activation::verified_editor_config(&admission, profile_db, custody_db, custody_scope, binding, &verified)?;
    // DocumentHub writers hold sessions while waiting for File Gate. Arming
    // under PROCESS_FILE_MUTATIONS would invert that order and deadlock.
    // First reject existing buffers and install the fail-closed *prewrite*
    // root. If later custody enrollment fails, new DocumentSession writers
    // still cannot fall back: they require a one-shot receipt, and the
    // unactivated guarded route explicitly refuses that receipt.
    core.documents.arm_durable_intents_for_root(&config.root)?;
    // An ordinary write can be BETWEEN its primary bytes and HistoryService
    // after releasing the File Gate. Drain those complete publications first.
    // This follows the DocumentHub sessions check; never invert that order.
    let _publication_fence = core.ordinary_note_enrollment_fence()?;
    // Keep the narrower primary-File Gate fence for the other (not yet
    // publication-leased) mutation entrypoints. Preserve File Gate ->
    // HistoryFiles ordering, and never acquire an OS lock while holding it.
    let _file_gate_fence = core.file_mutation_guard()?;
    let mut registry = core.guarded_editors.lock()
        .map_err(|_| refused("cooperative editor registry poisoned"))?;
    let already_active = activation::check_editor_overlap(&registry, &config)?;
    // This must succeed BEFORE any guarded File Gate route becomes reachable.
    // In particular, it refuses activation with open CRDT editor sessions
    // or an unreadable v2 SQLite write-intent journal.
    core.history.with_participant_enrollment_fence(|| {
        // Enrollment and an ordinary host-bound primary+history publication
        // use the SAME SQLite BEGIN IMMEDIATE epoch. Register globally FIRST
        // so another appdata cannot continue to view this root as unenrolled.
        // A subsequent failed local marker leaves global HOLD intact.
        activation::enroll_host_editor(core, &config, &verified)?;
        // Holding both local barriers prevents in-flight primary/history
        // writes from crossing the local participant transition.
        core.documents.enroll_guarded_participant(
            &config.root, &config.binding.vault_id.to_string(),
            &config.profile_db, &config.custody_db, &config.scope,
        )?;
        if !already_active {
            registry.push(config);
        }
        Ok(())
    })
}

/// A matching known path must never fall back to the unguarded writer just
/// because its SQLite records/OS lock are missing or corrupted.
fn selected(
    core: &Core,
    path: &Path,
) -> Result<Option<(ActiveEditorGuard, SyncRelativePath)>, FileCommandError> {
    let registry = core.guarded_editors.lock()
        .map_err(|_| refused("cooperative editor registry poisoned"))?;
    if registry.is_empty() {
        return Ok(None);
    }
    let canonical = fs::canonicalize(path).ok();
    let matching: Vec<&ActiveEditorGuard> = registry
        .iter()
        .filter(|config| {
            path.starts_with(&config.root)
                || canonical.as_ref().is_some_and(|resolved| resolved.starts_with(&config.root))
        })
        .collect();
    let [config] = matching.as_slice() else {
        if matching.is_empty() { return Ok(None); }
        return Err(refused("overlapping cooperative editor registration"));
    };
    let scoped = if path.starts_with(&config.root) {
        path
    } else {
        canonical.as_deref().ok_or_else(|| refused("cannot identify guarded editor target"))?
    };
    let relative = scoped.strip_prefix(&config.root)
        .map_err(|_| refused("guarded editor path escapes its root"))?;
    let relative = relative.to_str()
        .ok_or_else(|| refused("invalid guarded editor filename encoding"))?;
    let relative = SyncRelativePath::parse(relative)
        .map_err(|error| refused(format!("unsafe guarded editor relative path: {error:?}")))?;
    Ok(Some(((**config).clone(), relative)))
}

pub(crate) fn active_for(core: &Core, path: &Path) -> Result<bool, FileCommandError> {
    selected(core, path).map(|item| item.is_some())
}

/// Routing point invoked by the REAL File Gate write before its process mutex.
/// A false/missing receipt or newly busy lock is a denial, not unguarded
/// fallback. The outer checked path owns the lock through HistoryService.
pub(crate) fn maybe_write(
    core: &Core,
    path: &Path,
    content: &str,
    expected_hash: Option<&str>,
    source: Source,
    version_name: Option<&str>,
) -> Option<Result<FileWriteResult, FileCommandError>> {
    // Even if the guarded root has not been activated, a document thread
    // with an already FULL-synced prewrite intent must NOT fall back to the
    // unguarded legacy File Gate writer.
    // The ordinary no-sync editor fast path must not canonicalize/hash a
    // pathname for every save. Only a live attempt requires this comparison.
    let live_key = LIVE_DOCUMENT_ATTEMPT.with(|cell| {
        cell.borrow().as_ref().map(|attempt| attempt.key.clone())
    });
    let matching_key = live_key.filter(|live| {
        crate::search::paths::identity(path).as_str() == live.as_str()
    });
    let has_live_prewrite = matching_key.is_some();
    // Consume only the permit for THIS document, even on an early refusal.
    let _consume = matching_key.map(ConsumeDocumentAttempt);
    let selected = match selected(core, path) {
        Ok(None) if has_live_prewrite => return Some(Err(refused(
            "durable DocumentSession intent has no active S3 custody; refusing unguarded fallback",
        ))),
        Ok(None) => return None,
        Ok(Some(selected)) => selected,
        Err(error) => return Some(Err(error)),
    };
    Some((|| {
        let (config, relative) = selected;
        let expected = expected_hash.ok_or_else(|| {
            refused("cooperative editor save requires a disk-content CAS hash")
        })?;
        // No direct native/MCP File Gate save may mutate an armed root without
        // the crash-durable pre-intent that DocumentSession commits first.
        // This also verifies the EXACT old and intended new BLAKE3 digests.
        let proposed = blake3::hash(content.as_bytes()).to_hex().to_string();
        if !live_attempt_matches(core.guarded_instance_nonce, path, expected, &proposed) {
            return Err(refused("guarded File Gate requires a fresh one-shot DocumentSession attempt"));
        }
        core.documents.require_matching_durable_intent(path, expected, &proposed)?;
        let admission = RegisteredReadAdmission::open(core, &config.root)
            .map_err(|error| refused(format!("workspace registration changed: {error:?}")))?;
        let profiles = SqliteRegisteredS3Bindings::open(&admission, &config.profile_db)
            .map_err(|error| refused(format!("S3 profile admission failed: {error:?}")))?;
        let observed = profiles.load_for_registered(&admission)
            .map_err(|error| refused(format!("S3 profile recheck failed: {error:?}")))?;
        if observed.as_ref() != Some(&config.binding) {
            return Err(refused("cooperative S3 binding changed since activation"));
        }
        let custody = SqliteCustodyIdentityStore::open(&admission, &config.custody_db)
            .map_err(|error| refused(format!("custody store recheck failed: {error:?}")))?;
        let verified = custody.verify_registered_s3(&admission, &profiles, &config.scope)
            .map_err(|error| refused(format!("custody recheck failed: {error:?}")))?;
        if verified.vault_id != config.binding.vault_id ||
            verified.workspace_id != config.binding.workspace_id {
            return Err(refused("cooperative editor physical identity drift"));
        }
        save_existing_note_under_custody(
            &admission, &custody, config.binding.vault_id, &config.scope,
            &relative, content, expected, source, version_name,
        ).map_err(|error| match error {
            GuardedNoteWriteError::Denied(message) => refused(message),
            GuardedNoteWriteError::NeedsReview(message) =>
                FileCommandError::NeedsReview { message },
        })
    })())
}

#[cfg(test)]
mod tests {
    include!("guarded_editor_tests.rs");
}
