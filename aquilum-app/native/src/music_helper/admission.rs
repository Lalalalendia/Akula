//! Read-only image admission; NOT process-launch authority.
//! The caller will supply a trusted, release-bound digest, never an adjacent manifest.
#[path = "version.rs"] mod version;

use sha2::{Digest, Sha256};
use std::{
    ffi::OsStr, fs::{self, File, Metadata, OpenOptions}, io::{self, Read},
    os::windows::{ffi::OsStrExt, fs::{MetadataExt, OpenOptionsExt}},
    path::{Component, Path, PathBuf, Prefix},
};

const HOST: &str = "akula-app.exe";
const HELPER: &str = "akula-music.exe";
const MAX_IMAGE_BYTES: u64 = 128 * 1024 * 1024;
const REPARSE: u32 = 0x400;
const SHARE_READ: u32 = 1;
const OPEN_REPARSE: u32 = 0x0020_0000;
const BACKUP_SEMANTICS: u32 = 0x0200_0000;

#[derive(Clone, Copy)]
pub(crate) struct ImageIdentity { pub bytes: u64, pub sha256: [u8; 32] }

/// Keeps the same verified file and its installation directory open. No path
/// is exported here, and no executable is launched by this read-only stage.
#[must_use]
pub(crate) struct PinnedImage { _root: File, _image: File }

fn denied(reason: &'static str) -> io::Error {
    io::Error::new(io::ErrorKind::PermissionDenied, reason)
}
fn invalid(reason: &'static str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, reason)
}

fn local_absolute(path: &Path) -> bool {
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
fn check_path(path: &Path, directory: bool) -> io::Result<()> {
    if !ordinary(&fs::symlink_metadata(path)?, directory) {
        return Err(denied("music helper path is reparse or wrong type"));
    }
    Ok(())
}
fn check_ancestors(root: &Path) -> io::Result<()> {
    if !local_absolute(root) { return Err(denied("music helper root must be a local drive path")); }
    for ancestor in root.ancestors() { check_path(ancestor, true)?; }
    Ok(())
}
fn checked_open(path: &Path, directory: bool) -> io::Result<File> {
    check_path(path, directory)?;
    let file = OpenOptions::new().read(true).share_mode(SHARE_READ)
        .custom_flags(OPEN_REPARSE | if directory { BACKUP_SEMANTICS } else { 0 })
        .open(path)?;
    if !ordinary(&file.metadata()?, directory) { return Err(denied("held music object changed type")); }
    check_path(path, directory)?;
    Ok(file)
}
fn verify(file: &mut File, identity: ImageIdentity) -> io::Result<()> {
    if file.metadata()?.len() != identity.bytes { return Err(invalid("music helper size mismatch")); }
    let mut digest = Sha256::new();
    let mut remaining = identity.bytes;
    let mut buffer = [0u8; 65536];
    while remaining != 0 {
        let n = remaining.min(buffer.len() as u64) as usize;
        file.read_exact(&mut buffer[..n])?;
        digest.update(&buffer[..n]);
        remaining -= n as u64;
    }
    if file.read(&mut buffer[..1])? != 0 || file.metadata()?.len() != identity.bytes
        || digest.finalize()[..] != identity.sha256[..] {
        return Err(invalid("music helper digest mismatch"));
    }
    Ok(())
}
fn pin_for_host(host: &Path, identity: ImageIdentity) -> io::Result<PinnedImage> {
    if !local_absolute(host) || host.file_name() != Some(OsStr::new(HOST)) {
        return Err(denied("music helper requires installed Akula image"));
    }
    if !(64..=MAX_IMAGE_BYTES).contains(&identity.bytes) {
        return Err(invalid("music helper release identity size out of bounds"));
    }
    let root = host.parent().ok_or_else(|| denied("missing Akula install root"))?;
    check_ancestors(root)?;
    check_path(host, false)?;
    let pinned_root = checked_open(root, true)?;
    let path: PathBuf = root.join(HELPER);
    let mut image = checked_open(&path, false)?;
    verify(&mut image, identity)?;
    check_ancestors(root)?;
    check_path(&path, false)?;
    Ok(PinnedImage { _root: pinned_root, _image: image })
}

/// This function is not yet wired to runtime. In 08g the identity must come
/// from the approved release build (not a mutable file beside the helper).
/// The final process supervisor must retain and revalidate custody through
/// exact image creation; ancestor checks alone do not eliminate every race.
pub(crate) fn pin_current(identity: ImageIdentity) -> io::Result<PinnedImage> {
    if !version::supports_music(version::actual()?) {
        return Err(io::Error::new(io::ErrorKind::Unsupported, "music requires Windows 10 1809 or later"));
    }
    pin_for_host(&std::env::current_exe()?, identity)
}

#[cfg(test)]
#[path = "admission_tests.rs"] mod tests;
