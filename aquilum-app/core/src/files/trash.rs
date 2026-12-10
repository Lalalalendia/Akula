use crate::path_resolution::slash_path;
use super::error::FileCommandError;
use super::relocate::{
    relocate, remove_empty_ancestors, remove_empty_folders, remove_files, Placement, Relocated,
};
use crate::history::AQUILUM_FOLDER;
use crate::path_resolution::canonical_path;
use serde::Serialize;
use std::fs;
use std::path::{Component, Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use walkdir::WalkDir;

pub const TRASH_FOLDER: &str = ".trash";

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TrashState {
    pub path: String,
    pub count: u64,
    pub bytes: u64,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TrashedFile {
    pub path: String,
    pub original: String,
    pub deleted_at_ms: u64,
    pub bytes: u64,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TrashPage {
    pub total: usize,
    pub files: Vec<TrashedFile>,
}

pub fn trash_path(workspace: &Path) -> PathBuf {
    workspace.join(TRASH_FOLDER)
}

/// Reject a pre-existing symlink/junction at the workspace's trash root.
/// This is a stable-alias guard, NOT an OS handle-pinned defense against a
/// concurrent external process replacing a directory after this check.
fn checked_trash_root(trash: &Path) -> Result<bool, FileCommandError> {
    let metadata = match fs::symlink_metadata(trash) {
        Ok(metadata) => metadata,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(false),
        Err(error) => return Err(error.into()),
    };
    let unsafe_type = metadata.file_type().is_symlink() || !metadata.is_dir();
    #[cfg(windows)]
    let unsafe_type = {
        use std::os::windows::fs::MetadataExt;
        unsafe_type || (metadata.file_attributes() & 0x0000_0400 != 0)
    };
    if unsafe_type {
        return Err(FileCommandError::Io {
            message: format!("unsafe trash root (symlink/reparse or not a directory): {}", trash.display()),
        });
    }
    Ok(true)
}

pub fn trash_state_impl(workspace: &Path) -> Result<TrashState, FileCommandError> {
    let path = trash_path(workspace);
    checked_trash_root(&path)?;
    let (count, bytes) = trashed_notes(&path)
        .fold((0, 0), |(count, bytes), (_, metadata)| (count + 1, bytes + metadata.len()));
    Ok(TrashState {
        path: path.to_string_lossy().into_owned(),
        count,
        bytes,
    })
}

pub fn cleanup_trash_impl(
    workspace: &Path,
    retention_days: u32,
) -> Result<u64, FileCommandError> {
    let trash = trash_path(workspace);
    if retention_days == 0 || !checked_trash_root(&trash)? {
        return Ok(0);
    }
    let expired = expired_trash_files(&trash, retention_days);
    let removed = remove_files(&expired);
    remove_empty_folders(&trash);
    Ok(removed)
}

// Retention candidate enumeration runs outside the process-wide File Gate.
// Candidates are untrusted hints: every deletion rechecks age and root type
// only after acquiring the shared Core lock.
pub(crate) fn retention_expired_candidates(
    workspace: &Path,
    retention_days: u32,
) -> Result<Vec<PathBuf>, FileCommandError> {
    let trash = trash_path(workspace);
    if retention_days == 0 || !checked_trash_root(&trash)? {
        return Ok(Vec::new());
    }
    Ok(expired_trash_files(&trash, retention_days))
}

fn expired_trash_files(trash: &Path, retention_days: u32) -> Vec<PathBuf> {
    let lifetime = Duration::from_secs(u64::from(retention_days) * 24 * 60 * 60);
    let now = SystemTime::now();
    trashed_files(trash)
        .filter(|(_, metadata)| {
            metadata
                .modified()
                .ok()
                .and_then(|modified| now.duration_since(modified).ok())
                .is_some_and(|age| age > lifetime)
        })
        .map(|(path, _)| path)
        .collect()
}

// Caller MUST hold the process File Gate lock. Re-check a stale scan entry
// after waiting for restores or new trash arrivals, rather than blindly
// deleting the pathname selected by the earlier scan.
pub(crate) fn remove_still_expired_trash_candidate(
    workspace: &Path,
    candidate: &Path,
    retention_days: u32,
) -> Result<bool, FileCommandError> {
    if retention_days == 0 {
        return Ok(false);
    }
    let trash = trash_path(workspace);
    if !candidate.starts_with(&trash) || candidate == trash {
        return Err(FileCommandError::Io {
            message: format!("trash retention candidate outside selected root: {}", candidate.display()),
        });
    }
    if !checked_trash_root(&trash)? {
        return Ok(false);
    }
    let metadata = match fs::symlink_metadata(candidate) {
        Ok(metadata) => metadata,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(false),
        Err(error) => return Err(error.into()),
    };
    if !metadata.file_type().is_file() {
        return Ok(false);
    }
    let lifetime = Duration::from_secs(u64::from(retention_days) * 24 * 60 * 60);
    let expired = metadata
        .modified()
        .ok()
        .and_then(|modified| SystemTime::now().duration_since(modified).ok())
        .is_some_and(|age| age > lifetime);
    if !expired {
        return Ok(false);
    }
    match fs::remove_file(candidate) {
        Ok(()) => Ok(true),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(false),
        Err(error) => {
            eprintln!("[aquilum:files] retention candidate not removed {}: {error}", candidate.display());
            Ok(false)
        }
    }
}

// Directory enumeration is also read-only; each empty-directory removal is
// separately checked under the File Gate, so a concurrent restore wins cleanly.
pub(crate) fn retention_directory_candidates(workspace: &Path) -> Result<Vec<PathBuf>, FileCommandError> {
    let trash = trash_path(workspace);
    if !checked_trash_root(&trash)? {
        return Ok(Vec::new());
    }
    Ok(WalkDir::new(&trash)
        .min_depth(1)
        .contents_first(true)
        .into_iter()
        .filter_map(Result::ok)
        .filter(|entry| entry.file_type().is_dir())
        .map(|entry| entry.into_path())
        .collect())
}

// Caller MUST hold the process File Gate lock. Do not remove the .trash
// container itself. This does not defend against external process path swaps.
pub(crate) fn remove_still_empty_trash_directory(
    workspace: &Path,
    directory: &Path,
) -> Result<(), FileCommandError> {
    let trash = trash_path(workspace);
    if directory == trash || !directory.starts_with(&trash) {
        return Err(FileCommandError::Io {
            message: format!("trash retention directory outside selected root: {}", directory.display()),
        });
    }
    if !checked_trash_root(&trash)? {
        return Ok(());
    }
    let metadata = match fs::symlink_metadata(directory) {
        Ok(metadata) => metadata,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        Err(error) => return Err(error.into()),
    };
    if !metadata.is_dir() || metadata.file_type().is_symlink() {
        return Ok(());
    }
    #[cfg(windows)]
    if std::os::windows::fs::MetadataExt::file_attributes(&metadata) & 0x0000_0400 != 0 {
        return Ok(());
    }
    if fs::read_dir(directory).is_ok_and(|mut entries| entries.next().is_none()) {
        if let Err(error) = fs::remove_dir(directory) {
            eprintln!("[aquilum:files] empty retention directory not removed {}: {error}", directory.display());
        }
    }
    Ok(())
}

pub fn empty_trash_impl(workspace: &Path) -> Result<u64, FileCommandError> {
    let trash = trash_path(workspace);
    if !checked_trash_root(&trash)? {
        return Ok(0);
    }
    let files = trashed_files(&trash).map(|(path, _)| path).collect::<Vec<_>>();
    let removed = remove_files(&files);
    remove_empty_folders(&trash);
    Ok(removed)
}

pub fn list_trash_impl(workspace: &Path) -> Result<Vec<TrashedFile>, FileCommandError> {
    let trash = trash_path(workspace);
    checked_trash_root(&trash)?;
    let mut files = trashed_notes(&trash)
        .map(|(path, metadata)| TrashedFile {
            original: slash_path(&original_path(&trash, &path)),
            deleted_at_ms: metadata
                .modified()
                .ok()
                .and_then(|modified| modified.duration_since(UNIX_EPOCH).ok())
                .map_or(0, |since| since.as_millis() as u64),
            bytes: metadata.len(),
            path: path.to_string_lossy().into_owned(),
        })
        .collect::<Vec<_>>();
    files.sort_by(|left, right| {
        right
            .deleted_at_ms
            .cmp(&left.deleted_at_ms)
            .then_with(|| left.original.cmp(&right.original))
    });
    Ok(files)
}

pub fn trash_page_impl(
    workspace: &Path,
    offset: usize,
    limit: usize,
) -> Result<TrashPage, FileCommandError> {
    let files = list_trash_impl(workspace)?;
    Ok(TrashPage {
        total: files.len(),
        files: files.into_iter().skip(offset).take(limit).collect(),
    })
}

pub fn restore_from_trash_impl(
    workspace: &Path,
    trashed: &Path,
) -> Result<Relocated, FileCommandError> {
    checked_trash_root(&trash_path(workspace))?;
    let trash = canonical_path(&trash_path(workspace));
    let trashed = canonical_path(trashed);
    let relative = Some(original_path(&trash, &trashed))
        .filter(|relative| trashed.starts_with(&trash) && !relative.as_os_str().is_empty())
        .ok_or_else(|| FileCommandError::Io {
            message: format!("не в корзине: {}", trashed.display()),
        })?;
    if !trashed.exists() {
        return Err(FileCommandError::Io {
            message: format!("в корзине нет {}", relative.display()),
        });
    }
    let restored = relocate(&trashed, &canonical_path(workspace).join(relative), Placement::Workspace)?;
    remove_empty_ancestors(&trashed, &trash);
    Ok(restored)
}

pub fn move_to_trash_impl(
    workspace: &Path,
    entry: &Path,
) -> Result<Relocated, FileCommandError> {
    checked_trash_root(&trash_path(workspace))?;
    let target = trash_path(workspace).join(place_in_trash(workspace, entry));
    relocate(entry, &target, Placement::Trash)
}

pub fn ensure_trash_impl(workspace: &Path) -> Result<String, FileCommandError> {
    let path = trash_path(workspace);
    if !checked_trash_root(&path)? {
        fs::create_dir_all(&path)?;
        if !checked_trash_root(&path)? {
            return Err(FileCommandError::Io {
                message: format!("trash directory disappeared after creation: {}", path.display()),
            });
        }
    }
    Ok(path.to_string_lossy().into_owned())
}

fn place_in_trash(workspace: &Path, entry: &Path) -> PathBuf {
    canonical_path(entry)
        .strip_prefix(canonical_path(workspace))
        .ok()
        .filter(|relative| !relative.as_os_str().is_empty())
        .map(Path::to_path_buf)
        .or_else(|| entry.file_name().map(PathBuf::from))
        .unwrap_or_else(|| PathBuf::from("Заметка"))
}

pub fn original_path(trash: &Path, trashed: &Path) -> PathBuf {
    trashed
        .strip_prefix(trash)
        .map(|relative| {
            relative
                .components()
                .filter(|component| !is_copy_marker(component))
                .collect()
        })
        .unwrap_or_default()
}

fn is_copy_marker(component: &Component<'_>) -> bool {
    let Component::Normal(name) = component else {
        return false;
    };
    let name = name.to_string_lossy();
    name.strip_prefix('.')
        .is_some_and(|number| !number.is_empty() && number.bytes().all(|byte| byte.is_ascii_digit()))
}

pub fn trashed_notes(trash: &Path) -> impl Iterator<Item = (PathBuf, fs::Metadata)> + '_ {
    trashed_files(trash).filter(move |(path, _)| {
        let original = original_path(trash, path);
        !original.starts_with(AQUILUM_FOLDER)
    })
}

fn trashed_files(trash: &Path) -> impl Iterator<Item = (PathBuf, fs::Metadata)> {
    WalkDir::new(trash)
        .min_depth(1)
        .into_iter()
        .filter_map(Result::ok)
        .filter(|entry| entry.file_type().is_file())
        .filter_map(|entry| entry.metadata().ok().map(|metadata| (entry.into_path(), metadata)))
}

#[cfg(test)]
mod tests {
    include!("trash_tests.rs");
}
