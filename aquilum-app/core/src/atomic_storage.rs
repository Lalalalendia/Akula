//! Shared atomic byte publication. Callers remain responsible for admission and locking.
use crate::text::document_bytes::hash_bytes;
use atomic_write_file::AtomicWriteFile;
use std::io::Write;
use std::path::Path;

/// The one atomic publication sequence for both normal note files and
/// HistoryService version bytes. CAS must be checked after staging and before
/// commit; a failed CAS must never publish the temporary file.
pub(crate) fn write_atomic_bytes_impl<E: From<std::io::Error>>(
    path: &Path,
    bytes: &[u8],
    expected_hash: Option<&str>,
    return_hash: bool,
    check_expected_hash: impl FnOnce(&Path, &str) -> Result<(), E>,
) -> Result<Option<String>, E> {
    #[cfg(feature = "save-stage-probe")]
    let profile_start = std::time::Instant::now();
    // Some callers (primary note saves) need the new BLAKE3 digest. History
    // version persistence previously calculated one only to discard it.
    let hash = return_hash.then(|| hash_bytes(bytes));
    #[cfg(feature = "save-stage-probe")]
    let profile_hash = profile_start.elapsed();
    let mut file = AtomicWriteFile::open(path)?;
    #[cfg(test)]
    atomic_write_kill_probe(path, "after-temp-open");
    #[cfg(feature = "save-stage-probe")]
    let profile_open = profile_start.elapsed();
    #[cfg(test)]
    if std::env::var("AKULA_ATOMIC_KILL_STAGE").as_deref() == Ok("after-first-half") {
        let split = (bytes.len() / 2).max(1).min(bytes.len().saturating_sub(1));
        file.write_all(&bytes[..split])?;
        atomic_write_kill_probe(path, "after-first-half");
        file.write_all(&bytes[split..])?;
    } else {
        file.write_all(bytes)?;
    }
    #[cfg(not(test))]
    file.write_all(bytes)?;
    #[cfg(test)]
    atomic_write_kill_probe(path, "after-temp-write-before-cas");
    #[cfg(feature = "save-stage-probe")]
    let profile_write = profile_start.elapsed();

    if let Some(expected_hash) = expected_hash {
        check_expected_hash(path, expected_hash)?;
    }
    #[cfg(test)]
    atomic_write_kill_probe(path, "after-cas-before-commit");
    #[cfg(feature = "save-stage-probe")]
    let profile_cas = profile_start.elapsed();

    file.commit()?;
    #[cfg(test)]
    atomic_write_kill_probe(path, "after-commit");
    #[cfg(feature = "save-stage-probe")]
    {
        let profile_commit = profile_start.elapsed();
        let ms = |duration: std::time::Duration| duration.as_secs_f64() * 1000.0;
        eprintln!(
            "AKULA_SAVE_ATOMIC cas={} bytes={} hash_ms={:.4} open_ms={:.4} write_ms={:.4} cas_ms={:.4} commit_ms={:.4} total_ms={:.4} hash_used={}",
            u8::from(expected_hash.is_some()),
            bytes.len(),
            ms(profile_hash),
            ms(profile_open - profile_hash),
            ms(profile_write - profile_open),
            ms(profile_cas - profile_write),
            ms(profile_commit - profile_cas),
            ms(profile_commit),
            u8::from(return_hash),
        );
    }
    Ok(hash)
}

/// Persist app-owned settings with the same publication and digest behavior
/// as the previous unchecked document writer. This is not a File Gate entry.
pub(crate) fn write_settings_atomic(path: &Path, content: &str) -> std::io::Result<()> {
    write_atomic_bytes_impl(path, content.as_bytes(), None, true, |_, _| Ok(())).map(|_| ())
}

#[cfg(test)]
/// Test-only pause seam for hard-terminating the real atomic publisher at
/// filesystem phase boundaries. It can only park on a note inside an exact
/// disposable fixture; production builds contain neither this function nor
/// any environment-controlled writer behavior.
fn atomic_write_kill_probe(path: &Path, stage: &str) {
    if std::env::var("AKULA_ATOMIC_KILL_STAGE").as_deref() != Ok(stage) {
        return;
    }
    let workdir = std::env::var_os("AKULA_ATOMIC_KILL_WORKDIR")
        .expect("atomic kill probe requires a disposable workdir");
    let workdir = Path::new(&workdir);
    let canonical_workdir = crate::path_resolution::canonical_path(workdir);
    let canonical_target = crate::path_resolution::canonical_path(path);
    let relative = crate::path_resolution::strip_root(&canonical_workdir, &canonical_target)
        .expect("atomic kill probe target must stay inside its disposable workdir");
    let mut components = relative.components();
    let fixture = components.next().expect("atomic kill fixture directory");
    let target = components.next().expect("atomic kill target filename");
    assert!(
        components.next().is_none(),
        "atomic kill probe target must be one file"
    );
    assert!(
        fixture
            .as_os_str()
            .to_string_lossy()
            .starts_with("atomic-write-crash-fixture-"),
        "atomic kill probe target must be inside its named fixture"
    );
    assert_eq!(target.as_os_str(), std::ffi::OsStr::new("Reserved.md"));

    std::fs::write(workdir.join("atomic-write-kill-marker"), stage.as_bytes())
        .expect("write test-only atomic phase marker");
    loop {
        std::thread::park_timeout(std::time::Duration::from_millis(100));
    }
}
