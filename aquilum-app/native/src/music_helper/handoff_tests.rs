use super::*;
use super::super::{pin_for_host, ImageIdentity, HOST, HELPER, MAX_IMAGE_BYTES, invalid};
use sha2::{Digest, Sha256};
use std::{fs, path::PathBuf, io::Read};

fn fixture_bytes() -> (tempfile::TempDir, PathBuf, ImageIdentity) {
    let dir = tempfile::tempdir().unwrap();
    let host = dir.path().join(HOST);
    fs::write(&host, b"synthetic host").unwrap();
    let data = [42u8; 128];
    fs::write(dir.path().join(HELPER), data).unwrap();
    (dir, host, ImageIdentity { bytes: data.len() as u64, sha256: Sha256::digest(data).into() })
}

#[test]
fn same_bytes_at_a_different_path_are_not_the_pinned_image() {
    let (dir, host, identity) = fixture_bytes();
    let alias = dir.path().join("other.exe");
    fs::copy(dir.path().join(HELPER), &alias).unwrap();
    let pins = pin_for_host(&host, identity).unwrap();
    revalidate(&pins).unwrap();
    assert!(check_process_image(&pins, &alias).is_err());
    check_process_image(&pins, &dir.path().join(HELPER)).unwrap();
}

#[test]
fn invalid_executable_creation_releases_pins_after_error() {
    let (dir, host, identity) = fixture_bytes();
    {
        let pins = pin_for_host(&host, identity).unwrap();
        assert!(create(&pins).is_err(), "non-PE bytes must not create a child");
    }
    fs::write(dir.path().join(HELPER), b"unlocked").unwrap();
}

pub(super) fn source_identity(source: &Path) -> io::Result<ImageIdentity> {
    let file = fs::File::open(source)?;
    let size = file.metadata()?.len();
    if !(64..=MAX_IMAGE_BYTES).contains(&size) { return Err(invalid("unexpected CI helper size")); }
    let mut bytes = Vec::new();
    file.take(MAX_IMAGE_BYTES + 1).read_to_end(&mut bytes)?;
    if bytes.len() as u64 != size || !bytes.starts_with(b"MZ") {
        return Err(invalid("not a bounded source-built PE"));
    }
    Ok(ImageIdentity { bytes: size, sha256: Sha256::digest(&bytes).into() })
}

#[test]
#[ignore = "requires exact source-built Windows music helper from the existing CI lane"]
fn actual_source_built_helper_starts_with_verified_pins_and_fixed_argv() {
    assert_eq!(std::env::var("GITHUB_ACTIONS").as_deref(), Ok("true"));
    assert_eq!(std::env::var("RUNNER_OS").as_deref(), Ok("Windows"));
    assert_eq!(std::env::var("RUNNER_ENVIRONMENT").as_deref(), Ok("github-hosted"));
    assert_eq!(std::env::var("GITHUB_EVENT_NAME").as_deref(), Ok("pull_request"));
    let source = PathBuf::from(std::env::var_os("AKULA_MUSIC_HELPER_WITNESS").expect("source-built helper required"));
    assert_eq!(source.file_name().unwrap(), HELPER);
    let identity = source_identity(&source).unwrap();
    let dir = tempfile::tempdir().unwrap();
    let host = dir.path().join(HOST);
    let helper = dir.path().join(HELPER);
    fs::write(&host, b"synthetic installed host").unwrap();
    fs::copy(&source, &helper).unwrap();
    {
        let pins = pin_for_host(&host, identity).unwrap();
        let child = create(&pins).unwrap();
        assert!(fs::OpenOptions::new().write(true).open(&helper).is_err());
        assert!(fs::rename(&helper, dir.path().join("replacement.exe")).is_err());
        assert!(fs::rename(dir.path(), dir.path().with_extension("moved")).is_err());
        // Check a second time after the attempted mutations, while suspended.
        check_process_image(&pins, &child.image_path().unwrap()).unwrap();
        revalidate(&pins).unwrap();
        assert_eq!(child.resume_and_wait().unwrap(), 1);
        revalidate(&pins).unwrap();
        // The helper deliberately rejects this witness argv before backend opening.
        assert_eq!(run_rejected_argv(&pins).unwrap(), 1);
    }
    assert!(fs::OpenOptions::new().write(true).open(&helper).is_ok());
    println!("AKULA_MUSIC_HELPER_IMAGE_HANDOFF_PASS suspended=1 same_file_id=1 pinned=1 invalid_argv_exit=1 inherit=0 native_sessions=0");
}
