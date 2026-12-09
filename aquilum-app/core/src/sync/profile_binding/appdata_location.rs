//! App-private journal path custody, including platform hardlink checks.
use super::*;

pub(super) fn validate(
    admission: &RegisteredReadAdmission<'_>,
    database_path: &Path,
) -> Result<(), S3BindingError> {
    let parent = database_path.parent().ok_or(S3BindingError::InvalidStoreLocation)?;
    let leaf = database_path.file_name().ok_or(S3BindingError::InvalidStoreLocation)?;
    if leaf.is_empty() || leaf == "." || leaf == ".." {
        return Err(S3BindingError::InvalidStoreLocation);
    }
    let canonical_parent = fs::canonicalize(parent)?;
    let registered_root = fs::canonicalize(admission.registered_root_path())?;
    if canonical_parent.starts_with(&registered_root) {
        return Err(S3BindingError::InvalidStoreLocation);
    }
    verify_existing_path(database_path, &registered_root)
}

fn verify_existing_path(database_path: &Path, registered_root: &Path) -> Result<(), S3BindingError> {
    match fs::symlink_metadata(database_path) {
        Ok(metadata) => {
            if !metadata.is_file() || metadata.file_type().is_symlink()
                || fs::canonicalize(database_path)?.starts_with(registered_root)
            {
                return Err(S3BindingError::InvalidStoreLocation);
            }
            #[cfg(unix)]
            {
                use std::os::unix::fs::MetadataExt;
                if metadata.nlink() != 1 {
                    return Err(S3BindingError::InvalidStoreLocation);
                }
            }
            #[cfg(windows)]
            {
                use std::os::windows::fs::MetadataExt;
                if metadata.file_attributes() & 0x0000_0400 != 0 {
                    return Err(S3BindingError::InvalidStoreLocation);
                }
                // A hardlink outside the vault can still name the same NTFS
                // file object inside it. Reject multiple links, not just
                // reparse points and pathname aliases.
                let handle = fs::OpenOptions::new().read(true).open(database_path)?;
                let (_, _, links) = super::super::pinned_windows::file_identity_with_links(&handle)?;
                if links != 1 {
                    return Err(S3BindingError::InvalidStoreLocation);
                }
            }
        }
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
        Err(error) => return Err(S3BindingError::Io(error)),
    }
    Ok(())
}
