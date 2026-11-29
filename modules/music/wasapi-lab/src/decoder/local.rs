use super::DecodeError;
use std::path::{Component, Path, PathBuf, Prefix};

fn disk_path(path: &Path) -> bool {
    path.is_absolute()
        && matches!(path.components().next(), Some(Component::Prefix(p))
            if matches!(p.kind(), Prefix::Disk(_) | Prefix::VerbatimDisk(_)))
        && path.components().all(|c| match c {
            Component::Normal(name) => !name.to_string_lossy().contains(':'),
            _ => true,
        })
}

pub(super) fn validate(path: &Path) -> Result<PathBuf, DecodeError> {
    if !disk_path(path) {
        return Err(DecodeError::InvalidPath);
    }
    let path = std::fs::canonicalize(path).map_err(DecodeError::Io)?;
    if !disk_path(&path) || !std::fs::metadata(&path).map_err(DecodeError::Io)?.is_file() {
        return Err(DecodeError::InvalidPath);
    }
    let extension = path.extension().and_then(|e| e.to_str()).unwrap_or("");
    if !["wav", "mp3", "m4a", "aac", "flac", "wma"].iter()
        .any(|e| extension.eq_ignore_ascii_case(e))
    {
        return Err(DecodeError::UnsupportedFormat);
    }
    Ok(path)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_urls_unc_relative_and_alternate_streams() {
        for p in [r"https://example.org/a.mp3", r"\\server\share\a.mp3", "song.mp3",
            r"C:\song.mp3:hidden", r"\\.\PhysicalDrive0"] {
            assert!(!disk_path(Path::new(p)), "{p}");
        }
        assert!(disk_path(Path::new(r"C:\Music\song.mp3")));
    }
}
