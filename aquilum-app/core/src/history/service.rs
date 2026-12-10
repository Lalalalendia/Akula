use super::milestone::{self, MilestonePlan, Source};
use super::recovery;
use super::store;
use crate::files::error::FileCommandError;
use crate::files::trash::trash_path;
use crate::path_resolution::{identity, strip_root};
use serde::Serialize;
use std::collections::HashMap;
use std::fmt;
use std::fs;
use std::ops::{Deref, DerefMut};
use std::path::{Path, PathBuf};
use std::sync::{Arc, LazyLock, Mutex, MutexGuard, OnceLock};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::SystemTime;

mod access;
mod relocation;
mod save;
mod save_steps;

const DEVICE_FILE: &str = "device-id";

// Separate from Core File Gate. All HistoryService instances in one process
// serialize version-store reads and writes with native history maintenance.
// No code holding this mutex may acquire Core File Gate, emit host callbacks,
// or perform editor/DocumentHub reconciliation.
#[derive(Default)]
struct HistoryFilesShared {
    // A failed rename can leave version files in both trees. Block reads and
    // writes in every cooperating Core until the SAME transfer is retried.
    // This is in-memory, not a crash-durable recovery journal.
    blocked: HashMap<String, HistoryMoveBlock>,
}

#[derive(Clone)]
struct HistoryMoveBlock {
    from: String,
    to: String,
    reason: String,
    affected_roots: Vec<PathBuf>,
}

static PROCESS_HISTORY_FILES: LazyLock<Mutex<HistoryFilesShared>> =
    LazyLock::new(|| Mutex::new(HistoryFilesShared::default()));

pub struct HistoryService {
    device: String,
    state: Mutex<State>,
    /// Set once by Core::open before exposing any direct HistoryService API.
    /// Standalone HistoryService in legacy tests has no enrolled Core policy.
    guarded_participant: OnceLock<Arc<AtomicBool>>,
    // Once a Core is host-bound, direct history mutation without its held
    // shared enrollment epoch is forbidden, even in fresh private appdata.
    #[cfg(feature = "host-custody")]
    installed_host_requires_epoch: AtomicBool,
    #[cfg(test)]
    next_fault: Mutex<Option<HistoryFault>>,
}

/// A failed history operation is distinct from a successful primary note write.
#[derive(Debug)]
pub struct HistorySaveFailure {
    pub action: &'static str,
    pub message: String,
}

impl HistorySaveFailure {
    fn new(action: &'static str, error: impl fmt::Display) -> Self {
        Self { action, message: error.to_string() }
    }
}

impl fmt::Display for HistorySaveFailure {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "{}: {}", self.action, self.message)
    }
}

/// P0g-3b: point-in-time version observation verified while holding
/// PROCESS_HISTORY_FILES. Normal retention, reversion and direct same-user
/// edits can later remove/alter these bytes. This is NOT a persistent immutable
/// archive, an OS publication receipt or remote baseline authority.
/// Deliberately non-Clone and sealed: another crate module may inspect
/// this bounded observation but cannot manufacture a "verified" version.
#[must_use = "a verified version is only evidence at the time of inspection"]
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct VerifiedHistoryVersion {
    version_id: String,
    content_hash: String,
    content_length: usize,
}

#[allow(dead_code)]
impl VerifiedHistoryVersion {
    pub(crate) fn version_id(&self) -> &str {
        &self.version_id
    }

    pub(crate) fn content_hash(&self) -> &str {
        &self.content_hash
    }

    pub(crate) fn content_length(&self) -> usize {
        self.content_length
    }
}

/// Read-only cold-start observation for one registered note/version.
/// Deliberately not authority to replace any primary file or to acknowledge S3.
#[must_use = "a cold history observation is forensic only"]
#[derive(Debug, PartialEq, Eq)]
#[allow(dead_code)]
pub(crate) struct InertColdHistoryNote {
    registered_root: PathBuf,
    note: PathBuf,
    version_id: String,
    content_hash: String,
    content_length: u64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum HistorySaveEffect {
    NoChange,
    LabelOnly,
    Reverted,
    Updated,
    Created(String),
}

impl HistorySaveEffect {
    fn changed(&self) -> bool {
        !matches!(self, Self::NoChange)
    }

    fn candidate_version(&self) -> Option<&str> {
        match self {
            Self::Created(id) => Some(id),
            _ => None,
        }
    }
}

struct HistorySaveOutcome {
    effect: HistorySaveEffect,
    verified_version: Option<VerifiedHistoryVersion>,
}

impl HistorySaveOutcome {
    fn unchanged() -> Self {
        Self { effect: HistorySaveEffect::NoChange, verified_version: None }
    }

    fn changed(&self) -> bool {
        self.effect.changed()
    }
}

/// A primary note relocation already succeeded, but moving its history
/// did not. A partially moved history must not be announced as complete.
#[derive(Debug)]
pub struct HistoryMoveFailure {
    pub action: &'static str,
    pub message: String,
    pub may_have_partial_files: bool,
}

impl HistoryMoveFailure {
    fn new(action: &'static str, error: impl fmt::Display, may_have_partial_files: bool) -> Self {
        Self { action, message: error.to_string(), may_have_partial_files }
    }
}

impl fmt::Display for HistoryMoveFailure {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "{}: {}", self.action, self.message)
    }
}

#[cfg(test)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum HistoryFault {
    CreateVersion,
    UpdateVersion,
    NameVersion,
    RemoveVersion,
    MoveBefore,
    MoveAfterOneFile,
}

#[derive(Default)]
struct State {
    roots: Vec<PathBuf>,
    notes: HashMap<String, Note>,
}

// Always acquire PROCESS_HISTORY_FILES before the per-service state mutex.
// disk_before intentionally uses the per-service mutex alone, so a File Gate
// write does not wait on a potentially long history-retention scan.
struct HistoryFilesStateGuard<'a> {
    process: MutexGuard<'static, HistoryFilesShared>,
    state: MutexGuard<'a, State>,
}

impl HistoryFilesStateGuard<'_> {
    fn is_blocked(&self, key: &str) -> bool {
        self.process.blocked.contains_key(key)
    }

    fn assert_retry_pair(&self, from: &str, to: &str, action: &'static str) -> Result<(), HistoryMoveFailure> {
        for key in [from, to] {
            if let Some(block) = self.process.blocked.get(key) {
                if block.from != from || block.to != to {
                    return Err(HistoryMoveFailure::new(
                        action,
                        format!("history transfer still pending from {} to {}: {}", block.from, block.to, block.reason),
                        true,
                    ));
                }
            }
        }
        Ok(())
    }

    fn quarantine(&mut self, from: &str, to: &str, affected_roots: &[&Path], why: &str) {
        let block = HistoryMoveBlock {
            from: from.to_owned(),
            to: to.to_owned(),
            reason: why.to_owned(),
            affected_roots: affected_roots.iter().map(|path| path.to_path_buf()).collect(),
        };
        self.process.blocked.insert(from.to_owned(), block.clone());
        self.process.blocked.insert(to.to_owned(), block);
    }

    fn release_pair(&mut self, from: &str, to: &str) {
        self.process.blocked.remove(from);
        self.process.blocked.remove(to);
    }
}

impl Deref for HistoryFilesStateGuard<'_> {
    type Target = State;

    fn deref(&self) -> &State {
        &self.state
    }
}

impl DerefMut for HistoryFilesStateGuard<'_> {
    fn deref_mut(&mut self) -> &mut State {
        &mut self.state
    }
}

struct Note {
    dir: PathBuf,
    written_hash: Option<String>,
    last_edit: Option<SystemTime>,
    // On first-write failure, retain the pre-commit original. A later note
    // save cannot re-read it after the primary document has been replaced.
    pending_before: Option<(String, SystemTime)>,
}

impl Note {
    fn open(dir: PathBuf) -> Self {
        Self {
            dir,
            written_hash: None,
            last_edit: None,
            pending_before: None,
        }
    }
}

struct Located {
    key: String,
    vault: PathBuf,
    dir: PathBuf,
}

pub type Roots<'a> = &'a dyn Fn() -> Vec<PathBuf>;

pub struct NoteWrite<'a> {
    pub disk_before: Option<(String, SystemTime)>,
    pub text: &'a str,
    pub hash: &'a str,
    pub source: Source,
    pub name: Option<&'a str>,
}

#[derive(Default, Serialize)]
pub struct HistoryPage {
    pub total: usize,
    pub versions: Vec<store::VersionFile>,
}

#[derive(Serialize)]
pub struct VersionTexts {
    pub text: String,
    pub previous: Option<String>,
}

impl HistoryService {
    pub fn new(app_data: &Path) -> Self {
        Self {
            device: device_id(app_data),
            state: Mutex::default(),
            guarded_participant: OnceLock::new(),
            #[cfg(feature = "host-custody")]
            installed_host_requires_epoch: AtomicBool::new(false),
            #[cfg(test)]
            next_fault: Mutex::new(None),
        }
    }

    /// A Core must bind this before workers or UI callbacks can mutate
    /// history. A second bind is a construction error, not a policy reset.
    pub(crate) fn bind_guarded_participant_policy(&self, policy: Arc<AtomicBool>) {
        assert!(self.guarded_participant.set(policy).is_ok(),
            "history participant safety policy already installed");
    }

    #[cfg(feature = "host-custody")]
    pub(crate) fn require_installed_host_epoch(&self) {
        self.installed_host_requires_epoch.store(true, Ordering::Release);
    }

    fn denies_unverified_history_writes(&self) -> bool {
        let enrolled = self.guarded_participant.get()
            .is_some_and(|flag| flag.load(Ordering::Acquire));
        #[cfg(feature = "host-custody")]
        { enrolled || self.installed_host_requires_epoch.load(Ordering::Acquire) }
        #[cfg(not(feature = "host-custody"))]
        { enrolled }
    }

    /// Serialize the transition into participant HOLD with every in-flight
    /// direct HistoryService mutation across all cooperating Core instances.
    /// The caller MUST already own PROCESS_FILE_MUTATIONS and may NOT run
    /// callbacks, enter File Gate again, or execute a normal HistoryService
    /// mutator from inside the closure.
    #[cfg(feature = "sync-s3")]
    pub(crate) fn with_participant_enrollment_fence<T>(
        &self,
        operation: impl FnOnce() -> Result<T, FileCommandError>,
    ) -> Result<T, FileCommandError> {
        let _history_files = PROCESS_HISTORY_FILES.lock()
            .map_err(|_| FileCommandError::Task {
                message: "HistoryService enrollment fence poisoned; refusing participant activation".into(),
            })?;
        operation()
    }

    /// Serialize history version-store access across all Core instances.
    /// If the process-wide interlock was poisoned, fail closed instead of
    /// continuing to mutate possibly inconsistent history bytes.
    fn files_lock(&self) -> Option<HistoryFilesStateGuard<'_>> {
        let process = match PROCESS_HISTORY_FILES.lock() {
            Ok(guard) => guard,
            Err(_) => {
                eprintln!("[aquilum:history] process history-files lock poisoned; access refused");
                return None;
            }
        };
        let state = self.lock();
        Some(HistoryFilesStateGuard { process, state })
    }

    /// Run legacy migration and retention without acquiring Core File Gate.
    /// This takes the history-files mutex only, never the per-service state
    /// mutex; disk_before (which can run under File Gate) stays responsive.
    /// Full-tree housekeeping can delay other history operations but cannot
    /// block the ordinary File Gate mutex directly.
    pub fn maintain_retention(&self, workspace: &Path, retention_days: u32) -> Result<u64, &'static str> {
        if self.denies_unverified_history_writes() {
            return Err("history retention refused by enrolled workspace HOLD");
        }
        let guard = PROCESS_HISTORY_FILES
            .lock()
            .map_err(|_| "process history-files lock poisoned; refusing cleanup")?;
        if self.denies_unverified_history_writes() {
            return Err("history retention denied: participant HOLD activated while waiting for history lock");
        }
        // A failed transfer in one vault must not stall retention in every
        // unrelated vault. The global lock is still held only during work.
        if guard.blocked.values().any(|block| block.affected_roots.iter().any(|root| {
            root.as_path() == workspace || trash_path(root).as_path() == workspace
        })) {
            return Err("history relocation pending in selected workspace; retention deferred");
        }
        let recovery_root = if workspace.file_name().is_some_and(|name| name == ".trash") {
            workspace.parent().unwrap_or(workspace)
        } else {
            workspace
        };
        if !matches!(recovery::pending(recovery_root), Ok(false)) {
            return Err("pending or invalid on-disk history move intent; retention deferred");
        }
        store::adopt_quantum_history(workspace);
        store::adopt_quantum_history(&trash_path(workspace));
        Ok(store::remove_expired(workspace, retention_days))
    }

    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
    }
}

fn locate(state: &mut State, roots: Roots<'_>, note: &Path) -> Option<Located> {
    state.roots = roots();
    let preferred = match super::owner::unique_current(&state.roots, note) {
        Ok(index) => index,
        Err(error) => { report(note, "неоднозначная история", &error.to_string()); return None; }
    };
    let candidates = state.roots.iter().filter_map(|root|
        relative_inside(root, note).map(|relative| (root.clone(), relative))
    );
    let (vault, relative) = preferred
        .and_then(|index| state.roots.get(index).and_then(|root|
            relative_inside(root, note).map(|relative| (root.clone(), relative))))
        .or_else(|| candidates.into_iter().next())?;
    Some(Located { key: identity(note), dir: store::history_dir(&vault, &relative), vault })
}

fn relative_inside(root: &Path, path: &Path) -> Option<PathBuf> {
    strip_root(root, path)
        .filter(|relative| !relative.as_os_str().is_empty())
        .map(Path::to_path_buf)
}

/// Deny pre-existing directory aliases and malformed descendants for normal
/// history operations. The caller already holds PROCESS_HISTORY_FILES; a
/// External processes remain outside that guarantee.
fn allowed_history_directory(base: &Path, directory: &Path) -> bool {
    match store::checked_history_note_directory(base, directory) {
        Ok(()) => true,
        Err(error) => {
            report(directory, "заблокирована из-за небезопасного пути", &error.to_string());
            false
        }
    }
}

/// The intent record lives in the selected vault, rather than the private
/// app-data directory, so another Core can fail closed after a restart.
/// Scanning every known root also blocks cross-vault consumers that currently
/// have both workspaces registered. Separate-process admission remains a P0.
fn history_blocked(state: &HistoryFilesStateGuard<'_>, located: &Located) -> bool {
    if state.is_blocked(&located.key) {
        return true;
    }
    for root in &state.roots {
        match recovery::pending(root) {
            Ok(false) => {}
            Ok(true) => {
                report(root, "заблокирована незавершённым переносом", "persistent move intent");
                return true;
            }
            Err(error) => {
                report(root, "заблокирована повреждённым журналом переноса", &error.to_string());
                return true;
            }
        }
    }
    false
}

fn name_version(device: &str, dir: &Path, id: Option<String>, name: &str) -> Option<String> {
    let id = id.or_else(|| store::versions(dir).pop().map(|version| version.id))?;
    match store::write_name(dir, device, &id, name, SystemTime::now()) {
        Ok(()) => Some(id),
        Err(error) => {
            report(dir, "не записала название версии", &error.to_string());
            None
        }
    }
}

fn report(dir: &Path, what: &str, error: &str) {
    eprintln!("[aquilum:history] история {} {what}: {error}", dir.display());
}

fn device_id(app_data: &Path) -> String {
    let path = app_data.join(DEVICE_FILE);
    let stored = fs::read_to_string(&path)
        .ok()
        .map(|value| value.trim().to_owned())
        .filter(|value| value.len() == 8 && value.bytes().all(|byte| byte.is_ascii_hexdigit()));
    if let Some(device) = stored {
        return device;
    }
    let device = uuid::Uuid::new_v4().simple().to_string()[..8].to_owned();
    if let Err(error) = fs::create_dir_all(app_data).and_then(|()| fs::write(&path, &device)) {
        eprintln!("[aquilum:history] идентификатор устройства не сохранён: {error}");
    }
    device
}

#[cfg(test)]
mod tests {
    include!("service_lifecycle_tests.rs");
    include!("service_version_tests.rs");
}
