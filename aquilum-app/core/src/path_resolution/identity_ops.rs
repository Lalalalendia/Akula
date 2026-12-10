//! Shared lexical path identity and component comparison; not an authority check.
use std::path::Path;
use unicode_normalization::UnicodeNormalization;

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
}
