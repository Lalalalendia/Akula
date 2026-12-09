//! Integrity-checked, no-overwrite DESK-15 recovery candidates.
//! No zero-loss guarantee before a durable-write acknowledgment.
#![allow(dead_code)]
mod queue;
mod pending;
mod move_inventory;
mod quota;
#[cfg(test)] mod large_tests;
#[cfg(target_os = "windows")]
mod acl;
pub(super) use queue::{CaptureStatus, SnapshotQueue};
pub(crate) use move_inventory::{acquire_move_guard, has_unreviewed_shadow_under_move};

use std::fs::{self, File, OpenOptions};
use std::io::{self, Read, Write};
use std::path::{Component, Path, PathBuf};

use serde::{Deserialize, Serialize};
use uuid::Uuid;

const MAGIC: &[u8] = b"AKULA-NOTE-SHADOW-V1";
const MAX_TEXT: usize = 24 * 1024 * 1024;
const MAX_WIRE: usize = 48 * 1024 * 1024;
const MAX_RECORDS: usize = 256;

#[derive(Serialize, Deserialize)]
struct Shadow {
    version: u8,
    workspace: String,
    relative: String,
    baseline: String,
    revision: u64,
    body_hash: String,
    body: String,
}

pub(super) struct Candidate {
    pub(super) revision: u64,
    pub(super) body: String,
    pub(super) baseline: String,
    pub(super) source_changed: bool,
    pub(super) already_saved: bool,
    pub(super) file: PathBuf,
}

fn invalid(message: &'static str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, message)
}

fn denied(message: &'static str) -> io::Error {
    io::Error::new(io::ErrorKind::PermissionDenied, message)
}

#[cfg(target_os = "windows")]
fn reparse(meta: &fs::Metadata) -> bool {
    use std::os::windows::fs::MetadataExt;
    meta.file_attributes() & 0x400 != 0
}

#[cfg(not(target_os = "windows"))]
fn reparse(meta: &fs::Metadata) -> bool {
    meta.file_type().is_symlink()
}

fn checked_relative(vault: &Path, document: &Path) -> io::Result<String> {
    let relative = document.strip_prefix(vault).map_err(|_| denied("document outside workspace"))?;
    if relative.as_os_str().is_empty() || relative.components().any(|part| !matches!(part, Component::Normal(_))) {
        return Err(denied("unnormalized document path"));
    }
    if reparse(&fs::symlink_metadata(vault)?) {
        return Err(denied("workspace is a link/reparse point"));
    }
    let mut walked = vault.to_path_buf();
    for part in relative.components() {
        walked.push(part.as_os_str());
        if reparse(&fs::symlink_metadata(&walked)?) {
            return Err(denied("document path includes link/reparse point"));
        }
    }
    let root = fs::canonicalize(vault)?;
    let resolved = fs::canonicalize(document)?;
    if !resolved.starts_with(&root) || resolved == root || !fs::metadata(document)?.is_file() {
        return Err(denied("document does not resolve to a regular workspace file"));
    }
    relative.to_str().map(str::to_owned).ok_or_else(|| denied("non-UTF8 document path requires review"))
}

fn checked_directory(path: &Path, create: bool) -> io::Result<bool> {
    if create {
        match fs::create_dir(path) {
            Ok(()) => {}
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {}
            Err(error) => return Err(error),
        }
    }
    match fs::symlink_metadata(path) {
        Ok(meta) if meta.is_dir() && !reparse(&meta) => Ok(true),
        Ok(_) => Err(denied("recovery directory is a link or non-directory")),
        Err(error) if !create && error.kind() == io::ErrorKind::NotFound => Ok(false),
        Err(error) => Err(error),
    }
}

fn folder(data: &Path, workspace: Uuid, create: bool) -> io::Result<Option<PathBuf>> {
    let data_meta = fs::symlink_metadata(data)?;
    if !data_meta.is_dir() || reparse(&data_meta) {
        return Err(denied("application data is a link/reparse point"));
    }
    let base = data.join("akula-note-recovery-v1");
    let bucket = base.join(workspace.to_string());
    // Verify each segment BEFORE traversing or chmod: never follow a
    // pre-existing symlink/junction into an attacker-selected location.
    if !checked_directory(&base, create)? {
        return Ok(None);
    }
    #[cfg(target_os = "windows")]
    acl::restrict(&base)?;
    if !checked_directory(&bucket, create)? {
        return Ok(None);
    }
    #[cfg(target_os = "windows")]
    acl::restrict(&bucket)?;
    #[cfg(unix)]
    if create {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(&base, fs::Permissions::from_mode(0o700))?;
        fs::set_permissions(&bucket, fs::Permissions::from_mode(0o700))?;
    }
    Ok(Some(bucket))
}

fn key(relative: &str) -> String {
    blake3::hash(relative.as_bytes()).to_hex().to_string()
}

fn wire(image: &Shadow) -> io::Result<Vec<u8>> {
    let payload = serde_json::to_vec(image).map_err(io::Error::other)?;
    if payload.len() > MAX_WIRE - MAGIC.len() - 4 - 32 {
        return Err(invalid("snapshot exceeds maximum wire size"));
    }
    let mut bytes = Vec::with_capacity(MAGIC.len() + 4 + payload.len() + 32);
    bytes.extend_from_slice(MAGIC);
    bytes.extend_from_slice(&(payload.len() as u32).to_le_bytes());
    bytes.extend_from_slice(&payload);
    let digest = blake3::hash(&bytes);
    bytes.extend_from_slice(digest.as_bytes());
    Ok(bytes)
}

fn decode(bytes: &[u8]) -> io::Result<Shadow> {
    if !bytes.starts_with(MAGIC) || bytes.len() < MAGIC.len() + 4 + 32 || bytes.len() > MAX_WIRE {
        return Err(invalid("invalid recovery header/length"));
    }
    let offset = MAGIC.len();
    let count = u32::from_le_bytes(bytes[offset..offset + 4].try_into().unwrap()) as usize;
    if count > MAX_WIRE - offset - 4 - 32 {
        return Err(invalid("oversized recovery payload length"));
    }
    let end = offset + 4 + count;
    if end.checked_add(32) != Some(bytes.len()) {
        return Err(invalid("truncated or trailing recovery bytes"));
    }
    if blake3::hash(&bytes[..end]).as_bytes().as_slice() != &bytes[end..] {
        return Err(invalid("recovery checksum mismatch"));
    }
    let record: Shadow = serde_json::from_slice(&bytes[offset + 4..end]).map_err(io::Error::other)?;
    if record.version != 1
        || record.body.len() > MAX_TEXT
        || blake3::hash(record.body.as_bytes()).to_hex().as_str() != record.body_hash
    {
        return Err(invalid("invalid version or recovered body hash"));
    }
    Ok(record)
}

fn read_bounded(path: &Path) -> io::Result<Vec<u8>> {
    let meta = fs::symlink_metadata(path)?;
    if !meta.is_file() || reparse(&meta) || meta.len() > MAX_WIRE as u64 {
        return Err(denied("unsafe or oversized recovery record"));
    }
    // Upgrade a legacy shadow's inherited DACL before inspecting its plaintext.
    #[cfg(target_os = "windows")]
    acl::restrict(path)?;
    let mut bytes = Vec::new();
    File::open(path)?.take((MAX_WIRE + 1) as u64).read_to_end(&mut bytes)?;
    if bytes.len() > MAX_WIRE {
        return Err(invalid("recovery record changed size while reading"));
    }
    Ok(bytes)
}

/// Stage an immutable snapshot in private AppData; never touch the document.
/// Durability ACK follows sync and NO-REPLACE publication, not mere enqueue.
pub(super) fn stage(
    data: &Path,
    vault: &Path,
    workspace: Uuid,
    document: &Path,
    baseline: &str,
    revision: u64,
    body: &str,
) -> io::Result<PathBuf> {
    if body.len() > MAX_TEXT || baseline.len() != 64 || !baseline.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err(invalid("invalid snapshot body or source digest"));
    }
    let relative = checked_relative(vault, document)?;
    let bucket = folder(data, workspace, true)?.ok_or_else(|| invalid("missing recovery directory"))?;
    let _quota_lock = quota::acquire(&bucket)?;
    pending::clean_stale(&bucket)?;
    validate_existing_snapshots(&bucket, &relative)?;
    let target = bucket.join(format!("{}-{revision:020}.shadow", key(&relative)));
    let image = Shadow {
        version: 1,
        workspace: workspace.to_string(),
        relative,
        baseline: baseline.to_owned(),
        revision,
        body_hash: blake3::hash(body.as_bytes()).to_hex().to_string(),
        body: body.to_owned(),
    };
    let bytes = wire(&image)?;
    quota::admit(&bucket, bytes.len())?;
    publish_snapshot(&bucket, target, bytes)
}

fn validate_existing_snapshots(bucket: &Path, relative: &str) -> io::Result<()> {
    let prefix = format!("{}-", key(relative));
    // Refuse the 257th revision before writing; preserve older drafts.
    let existing = records(bucket, &prefix)?;
    if existing.len() >= MAX_RECORDS {
        return Err(denied("too many unsaved snapshot revisions; manual review required"));
    }
    for previous in &existing {
        let meta = fs::symlink_metadata(previous)?;
        if !meta.is_file() || reparse(&meta) {
            return Err(denied("unsafe existing recovery record"));
        }
    }
    Ok(())
}

fn publish_snapshot(bucket: &Path, target: PathBuf, bytes: Vec<u8>) -> io::Result<PathBuf> {
    let pending = bucket.join(format!(".{}.pending", Uuid::new_v4()));
    let mut options = OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let mut file = options.open(&pending)?;
    let written = file.write_all(&bytes).and_then(|_| file.sync_all());
    drop(file);
    if let Err(error) = written {
        let _ = fs::remove_file(&pending);
        return Err(error);
    }
    // Publish with NO-REPLACE hard-link semantics.
    let published = fs::hard_link(&pending, &target);
    let _ = fs::remove_file(&pending);
    match published {
        Ok(()) => {
            #[cfg(unix)]
            File::open(bucket)?.sync_all()?;
            Ok(target)
        }
        Err(error) if error.kind() == io::ErrorKind::AlreadyExists && read_bounded(&target)? == bytes => Ok(target),
        Err(error) => Err(error),
    }
}

fn records(bucket: &Path, prefix: &str) -> io::Result<Vec<PathBuf>> {
    let mut names = Vec::new();
    for entry in fs::read_dir(bucket)? {
        let entry = entry?;
        let filename = entry.file_name();
        let name = filename.to_str().ok_or_else(|| invalid("unreadable snapshot filename"))?;
        if name.starts_with(prefix) {
            if !name.ends_with(".shadow") || name.len() != prefix.len() + 20 + ".shadow".len()
                || !name[prefix.len()..prefix.len() + 20].bytes().all(|b| b.is_ascii_digit())
            {
                return Err(invalid("unrecognized snapshot revision"));
            }
            names.push(entry.path());
            if names.len() > MAX_RECORDS {
                return Err(invalid("too many snapshots, manual review required"));
            }
        }
    }
    names.sort();
    Ok(names)
}

fn verified_record(path: &Path, workspace: Uuid, relative: &str) -> io::Result<Shadow> {
    let record = decode(&read_bounded(path)?)?;
    if record.workspace != workspace.to_string() || record.relative != relative {
        return Err(invalid("snapshot identity mismatch"));
    }
    let expected = format!("{}-{:020}.shadow", key(relative), record.revision);
    if path.file_name().and_then(|n| n.to_str()) != Some(expected.as_str()) {
        return Err(invalid("snapshot revision does not match filename"));
    }
    Ok(record)
}

/// Only retire an older revision from THIS live editing session after a newer
/// shadow has been fsynced and published. Previous-session backups are not
/// passed to this function unless the user explicitly permitted new capture.
fn retire_superseded(
    data: &Path, vault: &Path, workspace: Uuid, document: &Path,
    previous_revision: u64, latest_revision: u64,
) -> io::Result<()> {
    if previous_revision >= latest_revision {
        return Err(invalid("recovery revisions must increase"));
    }
    let relative = checked_relative(vault, document)?;
    let bucket = folder(data, workspace, false)?
        .ok_or_else(|| invalid("missing recovery directory"))?;
    let prefix = key(&relative);
    let prior = bucket.join(format!("{prefix}-{previous_revision:020}.shadow"));
    let latest = bucket.join(format!("{prefix}-{latest_revision:020}.shadow"));
    // The successful normal save may have already retired this old snapshot.
    if matches!(fs::symlink_metadata(&prior), Err(ref error) if error.kind() == io::ErrorKind::NotFound) {
        return Ok(());
    }
    let older = verified_record(&prior, workspace, &relative)?;
    let newer = verified_record(&latest, workspace, &relative)?;
    if older.baseline != newer.baseline || older.revision >= newer.revision {
        return Err(invalid("snapshot identity or source baseline changed"));
    }
    fs::remove_file(&prior)?;
    #[cfg(unix)]
    File::open(&bucket)?.sync_all()?;
    Ok(())
}

/// Return the newest candidate for explicit user review; NEVER write to Vault.
pub(super) fn inspect(
    data: &Path,
    vault: &Path,
    workspace: Uuid,
    document: &Path,
) -> io::Result<Option<Candidate>> {
    let relative = checked_relative(vault, document)?;
    let Some(bucket) = folder(data, workspace, false)? else { return Ok(None) };
    let prefix = format!("{}-", key(&relative));
    let mut names = records(&bucket, &prefix)?;
    let Some(path) = names.pop() else { return Ok(None) };
    let record = verified_record(&path, workspace, &relative)?;
    let disk = aquilum_core::files::document::read_file_hash_impl(document)
        .map_err(|_| denied("cannot verify current source, manual review required"))?;
    Ok(Some(Candidate {
        revision: record.revision,
        body: record.body,
        baseline: record.baseline.clone(),
        source_changed: disk != record.baseline,
        already_saved: disk == record.body_hash,
        file: path,
    }))
}

/// Only an exact recorded revision that is already present on disk may lose
/// its backup. An asynchronous save request is never sufficient evidence.
pub(super) fn clear_after_verified_save(
    data: &Path, vault: &Path, workspace: Uuid, document: &Path, revision: u64,
) -> io::Result<bool> {
    let Some(candidate) = inspect(data, vault, workspace, document)? else { return Ok(false) };
    if candidate.revision != revision || !candidate.already_saved {
        return Ok(false);
    }
    // Before retiring prior revisions, validate all records: corrupt backups
    // require manual review, never partial deletion.
    let relative = checked_relative(vault, document)?;
    let Some(bucket) = folder(data, workspace, false)? else { return Ok(false) };
    let names = records(&bucket, &format!("{}-", key(&relative)))?;
    for path in &names {
        let record = verified_record(path, workspace, &relative)?;
        if record.revision > revision {
            return Ok(false);
        }
    }
    for path in names {
        fs::remove_file(path)?;
    }
    #[cfg(unix)]
    File::open(&bucket)?.sync_all()?;
    Ok(true)
}

// Shared single-document setup for recovery tests. Every invocation owns a
// fresh AppData and vault; test-specific admission and mutations remain local.
#[cfg(test)]
fn test_note_fixture(name: &str, initial: &str) -> (tempfile::TempDir, tempfile::TempDir, PathBuf) {
    let data = tempfile::tempdir().unwrap();
    let vault = tempfile::tempdir().unwrap();
    let doc = vault.path().join(name);
    fs::write(&doc, initial).unwrap();
    (data, vault, doc)
}

#[cfg(test)]
#[path = "recovery/tests.rs"]
mod tests;
