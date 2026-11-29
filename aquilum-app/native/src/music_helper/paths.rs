//! Fixed local paths and deny-write/delete file handles.
use super::denied;
use std::{fs::{self, File, Metadata, OpenOptions}, io, os::windows::{ffi::OsStrExt, fs::{MetadataExt, OpenOptionsExt}}, path::{Component, Path, Prefix}};

const REPARSE: u32 = 0x400;
const SHARE_READ: u32 = 1;
const OPEN_REPARSE: u32 = 0x0020_0000;
const BACKUP_SEMANTICS: u32 = 0x0200_0000;

pub(super) fn local_absolute(path: &Path) -> bool {
    let mut parts = path.components();
    if !matches!(parts.next(), Some(Component::Prefix(p))
        if matches!(p.kind(), Prefix::Disk(_) | Prefix::VerbatimDisk(_))) {
        return false;
    }
    if parts.next() != Some(Component::RootDir) { return false; }
    parts.all(|part| match part {
        Component::Normal(name) => {
            let mut last = 0;
            for unit in name.encode_wide() {
                if matches!(unit, 0 | 58) { return false; } // no ADS or NUL
                last = unit;
            }
            !matches!(last, 0 | 32 | 46) // no trailing space/dot aliases
        }
        _ => false,
    })
}
fn ordinary(meta: &Metadata, directory: bool) -> bool {
    meta.file_attributes() & REPARSE == 0 &&
        if directory { meta.is_dir() } else { meta.is_file() }
}
pub(super) fn check_path(path: &Path, directory: bool) -> io::Result<()> {
    if !ordinary(&fs::symlink_metadata(path)?, directory) {
        return Err(denied("music helper path is reparse or wrong type"));
    }
    Ok(())
}
pub(super) fn check_ancestors(root: &Path) -> io::Result<()> {
    if !local_absolute(root) { return Err(denied("music helper root must be a local drive path")); }
    for ancestor in root.ancestors() { check_path(ancestor, true)?; }
    Ok(())
}
pub(super) fn checked_open(path: &Path, directory: bool) -> io::Result<File> {
    check_path(path, directory)?;
    let file = OpenOptions::new().read(true).share_mode(SHARE_READ)
        .custom_flags(OPEN_REPARSE | if directory { BACKUP_SEMANTICS } else { 0 })
        .open(path)?;
    if !ordinary(&file.metadata()?, directory) { return Err(denied("held music object changed type")); }
    check_path(path, directory)?;
    Ok(file)
}
