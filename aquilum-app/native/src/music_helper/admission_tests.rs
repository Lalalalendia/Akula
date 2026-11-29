use super::*;
use std::{fs::{self, OpenOptions}, io::ErrorKind};

fn fixture() -> (tempfile::TempDir, PathBuf, ImageIdentity) {
    let dir = tempfile::tempdir().unwrap();
    let host = dir.path().join(HOST);
    fs::write(&host, b"synthetic host").unwrap();
    let bytes = [42u8; 128];
    fs::write(dir.path().join(HELPER), bytes).unwrap();
    let sha256: [u8; 32] = Sha256::digest(bytes).into();
    (dir, host, ImageIdentity { bytes: bytes.len() as u64, sha256 })
}
fn kind(result: io::Result<PinnedImage>) -> ErrorKind {
    match result { Ok(_) => panic!("unexpected admission"), Err(e) => e.kind() }
}

#[test]
fn supported_build_boundary_and_real_windows_version() {
    use version::{Version, supports_music};
    for (major, minor, build, supported) in [
        (6, 1, 7601, false), (6, 2, 9200, false), (6, 3, 9600, false),
        (10, 0, 17134, false), (10, 0, 17762, false), (10, 0, 17763, true),
        (10, 0, 19045, true), (10, 0, 26100, true), (11, 0, 1, true),
    ] { assert_eq!(supports_music(Version { major, minor, build }), supported); }
    let actual = version::actual().unwrap();
    assert!(actual.major >= 6);
}

#[test]
fn exact_local_sibling_and_release_size_bounds() {
    let (dir, host, identity) = fixture();
    assert_eq!(kind(pin_for_host(Path::new(HOST), identity)), ErrorKind::PermissionDenied);
    assert_eq!(kind(pin_for_host(&dir.path().join("unrelated.exe"), identity)), ErrorKind::PermissionDenied);
    assert_eq!(kind(pin_for_host(&host, ImageIdentity { bytes: 0, ..identity })), ErrorKind::InvalidData);
    assert_eq!(kind(pin_for_host(&host, ImageIdentity { bytes: MAX_IMAGE_BYTES + 1, ..identity })), ErrorKind::InvalidData);
    assert!(!local_absolute(Path::new(r"\\server\share\Akula")));
    assert!(!local_absolute(Path::new(r"C:\Akula:stream\akula-app.exe")));
    assert!(!local_absolute(Path::new(r"C:\Akula.\akula-app.exe")));
    assert!(local_absolute(&host));
    // The test executable is not the installed host. No fallback to PATH.
    assert!(pin_current(identity).is_err());
}

#[test]
fn correct_digest_pins_actual_bytes_against_write_and_rename() {
    let (dir, host, identity) = fixture();
    let helper = dir.path().join(HELPER);
    let pinned = pin_for_host(&host, identity).unwrap();
    let err = OpenOptions::new().write(true).open(&helper).unwrap_err();
    assert_eq!(err.raw_os_error(), Some(32));
    assert!(fs::rename(&helper, dir.path().join("other.exe")).is_err());
    drop(pinned);
    assert!(OpenOptions::new().write(true).open(&helper).is_ok());
    fs::rename(&helper, dir.path().join("other.exe")).unwrap();
}

#[test]
fn missing_wrong_type_wrong_length_and_same_length_tamper_are_rejected() {
    let (dir, host, identity) = fixture();
    let helper = dir.path().join(HELPER);
    fs::write(&helper, [43u8; 128]).unwrap();
    assert_eq!(kind(pin_for_host(&host, identity)), ErrorKind::InvalidData);
    fs::write(&helper, [42u8; 127]).unwrap();
    assert_eq!(kind(pin_for_host(&host, identity)), ErrorKind::InvalidData);
    fs::remove_file(&helper).unwrap();
    assert_eq!(kind(pin_for_host(&host, identity)), ErrorKind::NotFound);
    fs::create_dir(&helper).unwrap();
    assert_eq!(kind(pin_for_host(&host, identity)), ErrorKind::PermissionDenied);
}

#[test]
fn already_writable_file_cannot_be_admitted() {
    let (dir, host, identity) = fixture();
    let held = OpenOptions::new().write(true).open(dir.path().join(HELPER)).unwrap();
    assert!(pin_for_host(&host, identity).is_err());
    drop(held);
    drop(pin_for_host(&host, identity).unwrap());
}
