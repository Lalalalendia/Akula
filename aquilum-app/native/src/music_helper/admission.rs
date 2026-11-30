//! Read-only image admission; NOT process-launch authority.
//! The caller will supply a trusted, release-bound digest, never an adjacent manifest.
#[path = "version.rs"] mod version;
#[path = "paths.rs"] mod paths; #[path = "handoff_identity.rs"] mod identity;
#[path = "ancestor_pins.rs"] mod ancestor_pins; use ancestor_pins::AncestorPins;
use paths::{local_absolute, check_path, check_ancestors, checked_open};
use sha2::{Digest, Sha256};
use std::{ffi::OsStr, fs::File, io::{self, Read}, path::{Path, PathBuf}};

const HOST: &str = "akula-app.exe";
const HELPER: &str = "akula-music.exe";
const MAX_IMAGE_BYTES: u64 = 128 * 1024 * 1024;

#[derive(Clone, Copy)]
pub(crate) struct ImageIdentity { pub bytes: u64, pub sha256: [u8; 32] }

/// Keeps the same verified file and its installation directory open. No path
/// is exported here, and no executable is launched by this read-only stage.
#[must_use]
pub(crate) struct PinnedImage { ancestors: AncestorPins, root: File, image: File, path: PathBuf }

fn denied(reason: &'static str) -> io::Error {
    io::Error::new(io::ErrorKind::PermissionDenied, reason)
}
fn invalid(reason: &'static str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, reason)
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
    let ancestors = AncestorPins::acquire(root)?;
    check_path(host, false)?;
    let pinned_root = checked_open(root, true)?;
    let path: PathBuf = root.join(HELPER);
    let mut image = checked_open(&path, false)?;
    verify(&mut image, identity)?;
    ancestors.revalidate()?; check_path(&path, false)?;
    Ok(PinnedImage { ancestors, root: pinned_root, image, path })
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

#[cfg(test)] #[path = "admission_tests.rs"] mod tests;
#[cfg(test)] #[path = "handoff.rs"] mod handoff;
