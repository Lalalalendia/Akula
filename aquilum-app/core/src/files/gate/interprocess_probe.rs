//! Test-only two-process OS-lock evidence for future bilateral File Gate.
//!
//! No normal Akula writes, sync mutations or recovery tools call this module.
//! Files are created only in private tempfile vaults. Path-based open is NOT
//! a trusted root-relative, no-follow OS capability.

use crate::sync::filegate_lock_probe::{
    HeldProbeLock, PinnedProbeRoot, LOCK_NAME as TEST_LOCK_NAME,
};
use std::fs;
use std::io::{self, ErrorKind};
use std::path::{Path, PathBuf};

const CHILD_NAME: &str = "files::gate::interprocess_probe::tests::oslock_child_entrypoint";

struct HeldPair {
    _handles: Vec<HeldProbeLock>,
}

fn try_one(root: &Path) -> io::Result<Option<HeldProbeLock>> {
    PinnedProbeRoot::open(root)?.try_lock()
}

/// Two workspace identities and their pre-existing lock objects are
/// inspected through pinned OS handles, never opened by ambient leaf paths.
/// Sorting prevents deadlock among cooperating processes. No positive
/// result authorizes a real File Gate mutation or distributed commit.
fn try_both(left: &Path, right: &Path) -> io::Result<Option<HeldPair>> {
    let mut roots = [
        (fs::canonicalize(left)?, PinnedProbeRoot::open(left)?),
        (fs::canonicalize(right)?, PinnedProbeRoot::open(right)?),
    ];
    if roots[0].1.identity() == roots[1].1.identity() {
        return Err(io::Error::new(
            ErrorKind::InvalidInput,
            "two distinct pinned vault IDs required",
        ));
    }
    roots.sort_unstable_by(|a, b| a.0.cmp(&b.0));
    let mut handles = Vec::with_capacity(2);
    for (_, root) in &roots {
        match root.try_lock()? {
            Some(lock) => handles.push(lock),
            None => return Ok(None),
        }
    }
    Ok(Some(HeldPair { _handles: handles }))
}

#[cfg(test)]
mod tests {
    include!("interprocess_probe_tests.rs");
}
