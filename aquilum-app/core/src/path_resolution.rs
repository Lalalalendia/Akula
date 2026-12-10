//! Shared path canonicalization and identity for persistence and search; not a sandbox check.
use std::fs;
use std::path::{Path, PathBuf};
use unicode_normalization::UnicodeNormalization;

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

pub fn identity(path: &Path) -> String {
    let normalized: String = slash_path(path).nfc().collect();
    let normalized = normalized
        .strip_prefix("//?/UNC/")
        .map(|path| format!("//{path}"))
        .or_else(|| normalized.strip_prefix("//?/").map(ToOwned::to_owned))
        .unwrap_or(normalized);
    if cfg!(any(windows, target_os = "macos")) {
        normalized.trim_end_matches('/').to_lowercase()
    } else {
        normalized.trim_end_matches('/').to_owned()
    }
}

pub fn same_path(left: &Path, right: &Path) -> bool {
    left.as_os_str() == right.as_os_str() || identity(left) == identity(right)
}

pub fn strip_root<'a>(root: &Path, path: &'a Path) -> Option<&'a Path> {
    let mut rest = path.components();
    let inside = root.components().all(|part| {
        rest.next()
            .is_some_and(|other| same_path(Path::new(&part), Path::new(&other)))
    });
    inside.then_some(rest.as_path())
}

pub fn slash_path(path: &Path) -> String {
    path.to_string_lossy().replace('\\', "/")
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

    #[test]
    fn history_and_search_share_unicode_identity_and_component_boundaries() {
        let root = Path::new("vault/Мой план");
        let alias = Path::new("vault/Мои\u{306} план");
        let note = alias.join("Глава.md");
        assert!(same_path(root, alias));
        assert_eq!(identity(root), identity(alias));
        assert_eq!(strip_root(root, &note), Some(Path::new("Глава.md")));
        assert_eq!(crate::search::paths::strip_root(root, &note), strip_root(root, &note));
        assert_eq!(strip_root(Path::new("vault"), Path::new("vault-other/note.md")), None);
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
