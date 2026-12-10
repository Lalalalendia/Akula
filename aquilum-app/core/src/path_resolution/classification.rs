//! Shared note extensions and reserved path classification; not a sandbox check.
use std::ffi::OsStr;
use std::path::{Component, Path};
use walkdir::DirEntry;

// Only reserved application/system entries are hidden. Other dot folders are user data.
// Use ASCII case folding so service directories stay protected on Windows/macOS.
pub fn is_hidden_name(name: &OsStr) -> bool {
    let folded = name.to_string_lossy().to_ascii_lowercase();
    matches!(
        folded.as_str(),
        ".git" | ".obsidian" | ".aquilum" | ".trash" | ".quantum" | ".ds_store" | ".akula"
    ) || folded.starts_with("._")
        || folded.starts_with(".akula-")
        || folded.starts_with(".aquilum-")
}

pub fn is_visible_entry(entry: &DirEntry) -> bool {
    entry.depth() == 0 || !is_hidden_name(entry.file_name())
}

pub fn is_markdown(path: &Path) -> bool {
    path.extension()
        .and_then(|extension| extension.to_str())
        .is_some_and(|extension| extension.eq_ignore_ascii_case("md"))
}

pub fn is_note(path: &Path) -> bool {
    is_markdown(path) || is_plain_text(path)
}

pub fn is_plain_text(path: &Path) -> bool {
    path.extension()
        .and_then(|extension| extension.to_str())
        .is_some_and(|extension| extension.eq_ignore_ascii_case("txt"))
}

pub fn is_hidden(root: &Path, path: &Path) -> bool {
    path.strip_prefix(root).is_ok_and(|relative| {
        relative.components().any(|component| match component {
            Component::Normal(value) => is_hidden_name(value),
            _ => false,
        })
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn note_extensions_and_reserved_names_keep_the_existing_contract() {
        let root = Path::new("vault");
        assert!(is_markdown(Path::new("Note.MD")));
        assert!(is_plain_text(Path::new("Note.TxT")));
        assert!(is_note(Path::new("Note.MD")));
        assert!(is_note(Path::new("Note.txt")));
        assert!(!is_note(Path::new("Note.md.bak")));
        assert!(is_hidden(root, &root.join(".AKULA-SYNC-STAGE-temp.md")));
        assert!(is_hidden(root, &root.join(".Git/secret.md")));
        assert!(!is_hidden(root, &root.join(".user-notes/visible.md")));
        assert!(!is_hidden(root, Path::new("other/.git/note.md")));
        assert_eq!(
            crate::search::paths::is_note(Path::new("Note.TXT")),
            is_note(Path::new("Note.TXT")),
        );
    }
}
