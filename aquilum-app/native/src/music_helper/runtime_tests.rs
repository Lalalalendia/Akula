use super::*;
#[test]
fn candidate_identity_requires_exact_bounded_hex() {
    let h = "ab".repeat(32);
    assert!(binding(None,None).is_none());assert!(binding(Some("128"),None).is_none());assert!(binding(None,Some(&h)).is_none());
    let id = binding(Some("128"),Some(&h)).unwrap();
    assert_eq!(id.bytes, 128); assert_eq!(id.sha256, [0xab; 32]);
    for bad in ["0", "63", "134217729", "-1", "x"] { assert!(identity(bad, &h).is_none()); }
    for bad in ["", "ff", &"z".repeat(64), &"я".repeat(32)] { assert!(identity("128", bad).is_none()); }
}
#[test]
fn candidate_admission_releases_only_after_lease_drop() {
    let lease = Lease::acquire().unwrap();
    assert!(Lease::acquire().is_err());
    drop(lease);
    assert!(Lease::acquire().is_ok());
}
