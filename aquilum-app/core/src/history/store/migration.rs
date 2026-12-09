//! Legacy history migration. Existing versions are never overwritten.
use super::*;

pub(super) fn adopt_quantum_history(base: &Path) {
    let legacy = base.join(QUANTUM_FOLDER);
    let legacy_history = legacy.join(HISTORY_FOLDER);
    let target = history_root(base);
    let files = match prepare_migration(base, &legacy_history, &target) {
        Ok(Some(files)) => files,
        Ok(None) => return,
        Err(error) => {
            history_preflight_error("migration", base, &error);
            return;
        }
    };
    for file in files {
        if !migrate_one_version(base, &legacy_history, &target, file) {
            return;
        }
    }
    if let Err(error) = checked_history_prefix(base, &legacy_history) {
        history_preflight_error("migration cleanup", base, &error);
        return;
    }
    remove_empty_folders(&legacy);
    let _ = fs::remove_dir(&legacy);
}

fn prepare_migration(base: &Path, legacy_history: &Path, target: &Path) -> io::Result<Option<Vec<PathBuf>>> {
    checked_history_prefix(base, legacy_history)?;
    if !plain_directory(legacy_history)? {
        return Ok(None);
    }
    checked_history_prefix(base, target)?;
    let source_files = collect_plain_history_files(legacy_history)?;
    // Existing destination aliases must not cause a partial migration,
    // even if the link is in a different note's history subdirectory.
    if plain_directory(target)? {
        collect_plain_history_files(target)?;
    }
    for source in &source_files {
        let relative = source.strip_prefix(legacy_history).map_err(io::Error::other)?;
        let destination = target.join(relative);
        checked_history_prefix(base, source.parent().ok_or_else(|| {
            io::Error::new(ErrorKind::InvalidInput, "history source has no parent")
        })?)?;
        checked_history_prefix(base, destination.parent().ok_or_else(|| {
            io::Error::new(ErrorKind::InvalidInput, "history destination has no parent")
        })?)?;
    }
    Ok(Some(source_files))
}

fn migrate_one_version(base: &Path, legacy_history: &Path, target: &Path, file: PathBuf) -> bool {
    let Ok(relative) = file.strip_prefix(legacy_history) else {
        return false;
    };
    let destination = target.join(relative);
    let parent = match destination.parent() {
        Some(parent) => parent,
        None => return false,
    };
    // Re-check existing ancestors before each individual rename.
    if let Err(error) = checked_history_prefix(base, parent)
        .and_then(|()| checked_history_prefix(base, file.parent().unwrap_or(legacy_history)))
        .and_then(|()| {
            let metadata = fs::symlink_metadata(&file)?;
            plain_entry(&file, &metadata)?;
            if !metadata.is_file() {
                return Err(io::Error::new(ErrorKind::PermissionDenied, "source is not a file"));
            }
            Ok(())
        })
    {
        history_preflight_error("migration", base, &error);
        return false;
    }
    // symlink_metadata, not exists(), must detect even dangling links.
    match fs::symlink_metadata(&destination) {
        Ok(metadata) => {
            if let Err(error) = plain_entry(&destination, &metadata) {
                history_preflight_error("migration", base, &error);
                return false;
            }
            return true; // Existing versions are never overwritten.
        }
        Err(error) if error.kind() == ErrorKind::NotFound => (),
        Err(error) => {
            history_preflight_error("migration", base, &error);
            return false;
        }
    };
    let moved = fs::create_dir_all(parent)
        .and_then(|()| checked_history_prefix(base, parent))
        .and_then(|()| fs::rename(&file, &destination));
    if let Err(error) = moved {
        eprintln!("[aquilum:history] версия не перенесена из {}: {error}", file.display());
        return false; // Avoid subsequent partial operations on an unsafe tree.
    }
    true
}
