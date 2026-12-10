//! Shared path canonicalization and identity for persistence and search; not a sandbox check.
use std::fs;
use std::path::{Path, PathBuf};
mod classification;
mod identity_ops;
pub use self::classification::{
    is_hidden, is_hidden_name, is_markdown, is_note, is_plain_text, is_visible_entry,
};
pub use self::identity_ops::{identity, same_path, slash_path, strip_root};

pub fn canonical_path(path: &Path) -> PathBuf {
    let resolved = fs::canonicalize(path).or_else(|error| match (path.parent(), path.file_name()) {
        (Some(parent), Some(name)) => fs::canonicalize(parent).map(|parent| parent.join(name)),
        _ => Err(error),
    });
    normalize_extended_prefix(resolved.unwrap_or_else(|_| path.to_path_buf()))
}

pub(crate) fn normalize_extended_prefix(path: PathBuf) -> PathBuf {
    #[cfg(windows)]
    {
        let value = path.to_string_lossy();
        if let Some(path) = value.strip_prefix(r"\\?\UNC\") {
            return PathBuf::from(format!(r"\\{path}"));
        }
        if let Some(path) = value.strip_prefix(r"\\?\") {
            return PathBuf::from(path);
        }
    }
    path
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resolves_existing_parent_and_preserves_missing_parent_fallback() {
        let directory = tempfile::tempdir().unwrap();
        let root = normalize_extended_prefix(fs::canonicalize(directory.path()).unwrap());
        assert_eq!(canonical_path(directory.path()), root);
        assert_eq!(
            canonical_path(&directory.path().join("new.md")),
            root.join("new.md"),
        );
        let missing = directory.path().join("absent").join("new.md");
        assert_eq!(canonical_path(&missing), normalize_extended_prefix(missing.clone()));
    }

    #[cfg(windows)]
    #[test]
    fn strips_windows_extended_drive_and_unc_prefixes() {
        assert_eq!(
            normalize_extended_prefix(PathBuf::from(r"\\?\C:\vault\note.md")),
            PathBuf::from(r"C:\vault\note.md"),
        );
        assert_eq!(
            normalize_extended_prefix(PathBuf::from(r"\\?\UNC\server\share\note.md")),
            PathBuf::from(r"\\server\share\note.md"),
        );
    }
}
