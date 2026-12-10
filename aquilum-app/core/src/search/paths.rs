use super::error::SearchError;
use crate::path_resolution::normalize_extended_prefix;
pub use crate::path_resolution::{canonical_path, identity, same_path, slash_path, strip_root};
use std::ffi::OsStr;
use std::fs;
use std::path::{Component, Path, PathBuf};
use walkdir::{DirEntry, WalkDir};

pub fn canonical_workspace(workspace: &str) -> Result<PathBuf, SearchError> {
    let canonical = fs::canonicalize(workspace).map_err(|error| SearchError::InvalidWorkspace {
        message: error.to_string(),
    })?;
    Ok(normalize_extended_prefix(canonical))
}

pub fn same_workspace(root: &Path, workspace: &str) -> bool {
    canonical_workspace(workspace).is_ok_and(|workspace| same_path(root, &workspace))
}

pub fn relative_slash_path(root: &Path, path: &Path) -> String {
    slash_path(path.strip_prefix(root).unwrap_or(path))
}

pub fn strip_markdown_extension(value: &str) -> &str {
    value
        .get(..value.len().saturating_sub(3))
        .filter(|_| {
            value
                .get(value.len().saturating_sub(3)..)
                .is_some_and(|end| end.eq_ignore_ascii_case(".md"))
        })
        .unwrap_or(value)
}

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

pub fn markdown_files(root: &Path) -> impl Iterator<Item = PathBuf> {
    WalkDir::new(root)
        .into_iter()
        .filter_entry(is_visible_entry)
        .filter_map(Result::ok)
        .filter(|entry| entry.file_type().is_file() && is_markdown(entry.path()))
        .map(DirEntry::into_path)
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
#[path = "paths_tests.rs"]
mod tests;
