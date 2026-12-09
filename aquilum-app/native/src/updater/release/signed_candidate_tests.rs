    use super::*;
    use serde_json::json;

    fn fixture(data: &[u8], version: &str) -> Vec<u8> {
        let sha = digest_hex(data);
        serde_json::to_vec(&json!({
            "schema":1,
            "product":"Akula",
            "version":version,
            "source_commit":"a".repeat(40),
            "cargo_lock_sha256":"b".repeat(64),
            "artifacts":{
                "windows-x86_64":{"filename":"Akula_0.3.10_x64-setup.exe","sha256":"c".repeat(64),"size":12},
                "linux-x86_64-appimage":{
                    "filename":format!("akula-app_{version}_x86_64.AppImage"),
                    "sha256":sha,"size":data.len()
                },
                "linux-x86_64-deb":{"filename":"Akula_0.3.10_amd64.deb","sha256":"c".repeat(64),"size":12},
                "linux-x86_64-rpm":{"filename":"Akula-0.3.10-1.x86_64.rpm","sha256":"c".repeat(64),"size":12}
            }
        })).unwrap()
    }

    #[test]
    fn exact_structural_witness_accepts_only_matching_signed_shape_and_bytes() {
        let bytes = b"fixture package bytes";
        let raw = fixture(bytes, "0.3.10");
        let (version, source, sha) =
            inspect_authenticated(&raw, bytes, TARGET_LINUX_APPIMAGE, "0.3.9").unwrap();
        assert_eq!(version, "0.3.10");
        assert_eq!(source, "a".repeat(40));
        assert_eq!(sha, digest_hex(bytes));
    }

    #[test]
    fn windows_nsis_requires_exact_publisher_signed_package_identity() {
        // Structural checks here are deliberately not a signature verifier.
        // admit_with_trusted_key authenticates the entire manifest first.
        let package = b"synthetic Windows installer bytes";
        let mut entry: serde_json::Value =
            serde_json::from_slice(&fixture(b"other OS", "0.3.10")).unwrap();
        entry["artifacts"]["windows-x86_64"] = json!({
            "filename": "Akula_0.3.10_x64-setup.exe",
            "sha256": digest_hex(package),
            "size": package.len(),
        });
        let signed_shape = serde_json::to_vec(&entry).unwrap();
        let identity = inspect_authenticated(
            &signed_shape, package, TARGET_WINDOWS_NSIS, "0.3.9",
        ).unwrap();
        assert_eq!(identity.0, "0.3.10");
        assert_eq!(identity.2, digest_hex(package));

        let mut corrupted = package.to_vec();
        corrupted[0] ^= 1;
        assert!(inspect_authenticated(
            &signed_shape, &corrupted, TARGET_WINDOWS_NSIS, "0.3.9",
        ).unwrap_err().contains("downloaded bytes"));

        for wrong_version in ["0.3.10", "0.3.11"] {
            assert!(inspect_authenticated(
                &signed_shape, package, TARGET_WINDOWS_NSIS, wrong_version,
            ).unwrap_err().contains("not strictly newer"));
        }
        for wrong_name in [
            "Aquilum_0.3.10_x64-setup.exe",
            "Akula_0.3.10_arm64-setup.exe",
            "Akula_0.3.9_x64-setup.exe",
            "../Akula_0.3.10_x64-setup.exe",
        ] {
            let mut replaced = entry.clone();
            replaced["artifacts"]["windows-x86_64"]["filename"] = json!(wrong_name);
            assert!(inspect_authenticated(
                &serde_json::to_vec(&replaced).unwrap(),
                package, TARGET_WINDOWS_NSIS, "0.3.9",
            ).is_err(), "{wrong_name}");
        }
        assert!(inspect_authenticated(
            &signed_shape, package, TARGET_LINUX_APPIMAGE, "0.3.9",
        ).is_err(), "the same signed entry must not authorize a different platform");
    }

    #[test]
    fn windows_only_signed_manifest_shape_matches_protected_candidate_workflow() {
        let payload = b"real Windows NSIS bytes synthetic fixture";
        let version = "0.3.10";
        let manifest = serde_json::to_vec(&json!({
            "schema": 1,
            "product": "Akula",
            "version": version,
            "source_commit": "a".repeat(40),
            "cargo_lock_sha256": "b".repeat(64),
            "artifacts": {
                "windows-x86_64": {
                    "filename": format!("Akula_{version}_x64-setup.exe"),
                    "sha256": digest_hex(payload),
                    "size": payload.len()
                }
            }
        })).unwrap();
        let accepted = inspect_authenticated(
            &manifest, payload, TARGET_WINDOWS_NSIS, "0.3.9",
        ).unwrap();
        assert_eq!(accepted.0, version);
        assert_eq!(accepted.2, digest_hex(payload));

        // A Windows-only signed manifest MUST NOT authorize Linux:
        // absence is semantically different from a zero-byte package.
        let missing = inspect_authenticated(
            &manifest, payload, TARGET_LINUX_APPIMAGE, "0.3.9",
        ).unwrap_err();
        assert!(missing.contains("required signed AppImage artifact missing"), "{missing}");

        let mut changed: serde_json::Value = serde_json::from_slice(&manifest).unwrap();
        changed["artifacts"]["linux-x86_64-appimage"] = json!({
            "filename": "Aquilum_0.3.10_x86_64.AppImage",
            "sha256": digest_hex(payload),
            "size": payload.len()
        });
        assert!(inspect_authenticated(
            &serde_json::to_vec(&changed).unwrap(), payload, TARGET_WINDOWS_NSIS, "0.3.9",
        ).is_err(), "a malformed other-OS artifact must still be rejected");
    }

    #[test]
    fn signed_offer_metadata_refuses_rollback_missing_platform_and_unknown_fields() {
        let data = b"synthetic bytes";
        let raw = fixture(data, "0.3.10");
        let offer = inspect_offer_authenticated(&raw, TARGET_LINUX_APPIMAGE, "0.3.9")
            .unwrap().expect("newer authenticated offer");
        assert_eq!(offer.version, "0.3.10");
        assert_eq!(offer.size, data.len() as u64);
        assert_eq!(offer.sha256, digest_hex(data));

        // Equal is not a new offer; an older signed manifest is a HOLD.
        assert!(inspect_offer_authenticated(&raw, TARGET_LINUX_APPIMAGE, "0.3.10")
            .unwrap().is_none());
        assert!(inspect_offer_authenticated(&raw, TARGET_LINUX_APPIMAGE, "0.3.11")
            .unwrap_err().contains("not strictly newer"));
        let mut changed: serde_json::Value = serde_json::from_slice(&raw).unwrap();
        changed["artifacts"].as_object_mut().unwrap()
            .remove("linux-x86_64-appimage");
        assert!(inspect_offer_authenticated(
            &serde_json::to_vec(&changed).unwrap(), TARGET_LINUX_APPIMAGE, "0.3.9",
        ).unwrap_err().contains("required signed AppImage artifact missing"));
        let mut changed: serde_json::Value = serde_json::from_slice(&raw).unwrap();
        changed["untrusted_url"] = json!("https://other.example/update.exe");
        assert!(inspect_offer_authenticated(
            &serde_json::to_vec(&changed).unwrap(), TARGET_LINUX_APPIMAGE, "0.3.9",
        ).is_err());
    }

    #[test]
    fn changed_same_size_bytes_are_rejected() {
        let data = b"fixture package bytes";
        let mut tampered = data.to_vec();
        tampered[0] ^= 1;
        let raw = fixture(data, "0.3.10");
        assert!(inspect_authenticated(&raw, &tampered, TARGET_LINUX_APPIMAGE, "0.3.9")
            .unwrap_err().contains("downloaded bytes"));
    }

    #[test]
    fn product_platform_version_and_downgrade_require_strict_identity() {
        let bytes = b"new";
        let raw = fixture(bytes, "0.3.10");
        assert!(inspect_authenticated(&raw, bytes, "windows-x86_64", "0.3.9").is_err());
        assert!(inspect_authenticated(&raw, bytes, TARGET_LINUX_APPIMAGE, "0.3.10").is_err());
        assert!(inspect_authenticated(&raw, bytes, TARGET_LINUX_APPIMAGE, "0.3.11").is_err());
        for version in ["0.3.9-rc.1", "0.03.10", "0.3", "0.3.0.1", "999999999999.0.0"] {
            assert!(numeric_version(version).is_err(), "{version}");
        }
        let mut doc: serde_json::Value = serde_json::from_slice(&raw).unwrap();
        doc["product"] = json!("Aquilum");
        assert!(inspect_authenticated(&serde_json::to_vec(&doc).unwrap(), bytes, TARGET_LINUX_APPIMAGE, "0.3.9").is_err());
    }

    #[test]
    fn unknown_fields_and_missing_selected_platform_refuse_admission() {
        let bytes = b"new";
        let raw = fixture(bytes, "0.3.10");
        let mut doc: serde_json::Value = serde_json::from_slice(&raw).unwrap();
        // An unused platform may be omitted by a single-OS publisher.
        doc["artifacts"].as_object_mut().unwrap().remove("linux-x86_64-rpm");
        assert!(inspect_authenticated(&serde_json::to_vec(&doc).unwrap(), bytes, TARGET_LINUX_APPIMAGE, "0.3.9").is_ok());
        // But omitting the selected AppImage must fail closed.
        doc["artifacts"].as_object_mut().unwrap().remove("linux-x86_64-appimage");
        assert!(inspect_authenticated(&serde_json::to_vec(&doc).unwrap(), bytes, TARGET_LINUX_APPIMAGE, "0.3.9")
            .unwrap_err().contains("required signed AppImage artifact missing"));
        let mut doc: serde_json::Value = serde_json::from_slice(&raw).unwrap();
        doc["artifacts"]["other-os"] = json!({"filename":"other","sha256":"c".repeat(64),"size":12});
        assert!(inspect_authenticated(&serde_json::to_vec(&doc).unwrap(), bytes, TARGET_LINUX_APPIMAGE, "0.3.9").is_err());
        let repeated = String::from_utf8(raw).unwrap().replace("\"product\":\"Akula\"",
            "\"product\":\"Akula\",\"product\":\"Aquilum\"");
        assert!(inspect_authenticated(repeated.as_bytes(), bytes, TARGET_LINUX_APPIMAGE, "0.3.9").is_err());
    }

    #[test]
    fn malformed_other_platform_cannot_hide_inside_signed_linux_candidate() {
        let bytes = b"new";
        let raw = fixture(bytes, "0.3.10");
        for platform in ["windows-x86_64", "linux-x86_64-deb", "linux-x86_64-rpm"] {
            let mut doc: serde_json::Value = serde_json::from_slice(&raw).unwrap();
            doc["artifacts"][platform]["sha256"] = json!("not-an-actual-sha256");
            assert!(
                inspect_authenticated(
                    &serde_json::to_vec(&doc).unwrap(), bytes,
                    TARGET_LINUX_APPIMAGE, "0.3.9",
                ).is_err(),
                "malformed {platform} digest was accepted"
            );
            let mut doc: serde_json::Value = serde_json::from_slice(&raw).unwrap();
            doc["artifacts"][platform]["filename"] = json!("Aquilum-malicious-package");
            assert!(
                inspect_authenticated(
                    &serde_json::to_vec(&doc).unwrap(), bytes,
                    TARGET_LINUX_APPIMAGE, "0.3.9",
                ).is_err(),
                "wrong {platform} filename was accepted"
            );
        }
    }

    #[test]
    fn signed_filename_and_size_cannot_be_substituted() {
        let bytes = b"new";
        let raw = fixture(bytes, "0.3.10");
        let mut doc: serde_json::Value = serde_json::from_slice(&raw).unwrap();
        doc["artifacts"]["linux-x86_64-appimage"]["filename"] = json!("Aquilum_0.3.10_x86_64.AppImage");
        assert!(inspect_authenticated(&serde_json::to_vec(&doc).unwrap(), bytes, TARGET_LINUX_APPIMAGE, "0.3.9").is_err());
        let mut doc: serde_json::Value = serde_json::from_slice(&raw).unwrap();
        doc["artifacts"]["linux-x86_64-appimage"]["size"] = json!(99999999);
        assert!(inspect_authenticated(&serde_json::to_vec(&doc).unwrap(), bytes, TARGET_LINUX_APPIMAGE, "0.3.9").is_err());
    }

    // Run through the dedicated signed-candidate step in Application CI.
    // It generates two disposable Minisign keypairs and signs the exact JSON
    // fixture with the standalone CLI; this test exercises the real Rust
    // minisign_verify wrapper, not a stub or a mocked signature validator.
    #[test]
    #[ignore = "CI supplies a real ephemeral Minisign-signed manifest"]
    fn ephemeral_minisign_fixture_accepts_exact_bytes() {
        use base64::Engine;
        use std::{env, fs, path::PathBuf};
        let root = PathBuf::from(
            env::var("AKULA_SIGNED_CANDIDATE_TEST_ROOT")
                .expect("real Minisign fixture directory required by CI"),
        );
        let manifest = fs::read(root.join("manifest.json")).unwrap();
        let signature = base64::engine::general_purpose::STANDARD
            .encode(fs::read(root.join("manifest.minisig")).unwrap());
        let key = base64::engine::general_purpose::STANDARD
            .encode(fs::read(root.join("publisher.pub")).unwrap());
        let wrong_key = base64::engine::general_purpose::STANDARD
            .encode(fs::read(root.join("other.pub")).unwrap());
        let payload = fs::read(root.join("payload.AppImage")).unwrap();

        let candidate = admit_with_trusted_key(
            &manifest, &signature, payload.clone(), &key,
            TARGET_LINUX_APPIMAGE, "0.3.9",
        ).expect("the actual CLI-generated Minisign signature must verify");
        assert_eq!(candidate.bytes(), payload.as_slice());
        assert_eq!(candidate.version(), "0.3.10");
        assert_eq!(candidate.source_commit(), "a".repeat(40));
        assert_eq!(candidate.sha256(), digest_hex(&payload));

        let mut changed = payload.clone();
        changed[0] ^= 0x01;
        let error = admit_with_trusted_key(
            &manifest, &signature, changed, &key, TARGET_LINUX_APPIMAGE, "0.3.9",
        ).unwrap_err();
        assert!(error.contains("downloaded bytes"), "{error}");

        let error = admit_with_trusted_key(
            &manifest, &signature, payload.clone(), &wrong_key,
            TARGET_LINUX_APPIMAGE, "0.3.9",
        ).unwrap_err();
        assert!(error.contains("authentication failed"), "{error}");

        let mut altered_manifest = manifest.clone();
        altered_manifest.push(b' ');
        let error = admit_with_trusted_key(
            &altered_manifest, &signature, payload.clone(), &key,
            TARGET_LINUX_APPIMAGE, "0.3.9",
        ).unwrap_err();
        assert!(error.contains("authentication failed"), "{error}");

        let error = admit_with_trusted_key(
            &manifest, &signature, payload.clone(), &key,
            TARGET_LINUX_APPIMAGE, "0.3.10",
        ).unwrap_err();
        assert!(error.contains("not strictly newer"), "{error}");

        #[cfg(target_os = "linux")]
        {
            // A real ephemeral Minisign signature is the *only* positive
            // source for this sealed candidate; stage its exact bytes on
            // Linux under a genuine flock and rehash the written inode.
            let installation = root.join("signed-stage-fixture");
            fs::create_dir(&installation).unwrap();
            let active = installation.join("akula-app_0.3.9_x86_64.AppImage");
            let unrelated = installation.join("Aquilum.AppImage");
            let old = b"old installed Akula, never overwritten during staging";
            let sentinel = b"pre-existing Aquilum bytes: do not mutate";
            fs::write(&active, old).unwrap();
            fs::write(&unrelated, sentinel).unwrap();

            // Even a structurally and cryptographically valid TEST candidate
            // cannot activate production staging with the shipped empty key.
            let denied = admit_with_trusted_key(
                &manifest, &signature, payload.clone(), &key,
                TARGET_LINUX_APPIMAGE, "0.3.9",
            ).unwrap();
            let denied_path = installation.join("never-installed-akula.AppImage");
            let refused = crate::updater::linux_signed_stage::stage_signed_candidate(
                &denied_path, "fedcba9876543210fedcba9876543210", denied,
            ).err().expect("production staging must refuse even a valid test key");
            assert!(refused.contains("HOLD"));
            assert!(!denied_path.exists());

            let lease = crate::updater::linux_signed_stage::stage_verified_for_test(
                &active, "0123456789abcdef0123456789abcdef", candidate,
            ).expect("exact signed bytes must be admitted to a locked stage");
            assert_eq!(lease.version(), "0.3.10");
            assert_eq!(lease.source_commit(), "a".repeat(40));
            assert_eq!(lease.digest(), digest_hex(&payload));
            lease.rehash().expect("disk inode must still match signed candidate");
            let staged = lease.stage_path().join("candidate.AppImage");
            assert_eq!(fs::read(&staged).unwrap(), payload);
            assert_eq!(fs::read(&active).unwrap(), old.to_vec());
            assert_eq!(fs::read(&unrelated).unwrap(), sentinel.to_vec());

            let mut damaged = payload.clone();
            damaged[0] ^= 1;
            fs::write(&staged, &damaged).unwrap();
            assert!(lease.rehash().unwrap_err().contains("staged disk bytes"));
            assert_eq!(fs::read(&active).unwrap(), old.to_vec());
            assert_eq!(fs::read(&unrelated).unwrap(), sentinel.to_vec());

            fs::remove_file(&staged).unwrap();
            std::os::unix::fs::symlink(&unrelated, &staged).unwrap();
            assert!(lease.rehash().is_err(), "symlink must fail closed");
            assert_eq!(fs::read(&unrelated).unwrap(), sentinel.to_vec());

            // Repair the disposable stage and exercise actual rename-publish
            // followed by missing-GUI-ACK rollback under the SAME flock.
            // No production feature or publisher trust setting is modified.
            fs::remove_file(&staged).unwrap();
            fs::write(&staged, &payload).unwrap();
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(&staged, fs::Permissions::from_mode(0o755)).unwrap();
            fs::File::open(&staged).unwrap().sync_all().unwrap();
            fs::File::open(lease.stage_path()).unwrap().sync_all().unwrap();
            lease.rehash().unwrap();
            lease.prove_missing_ack_rollback()
                .expect("signed test candidate must preserve the previous version after missing ACK");
            assert_eq!(fs::read(&active).unwrap(), old.to_vec());
            assert_eq!(fs::read(lease.stage_path().join("failed.AppImage")).unwrap(), payload);
            assert_eq!(fs::read(&unrelated).unwrap(), sentinel.to_vec());
            drop(lease);
            println!("AKULA_SIGNED_LINUX_STAGE_PASS real_minisign=1 fsync=1 disk_sha256=1 tamper_hold=1 aquilum_intact=1");
            println!("AKULA_SIGNED_LINUX_ROLLBACK_PASS signed_candidate=1 v1_restored=1 v2_preserved_as_failed=1");
        }
    }

    #[test]
    #[ignore = "CI supplies the real ephemeral Minisign-signed Windows manifest"]
    fn ephemeral_minisign_windows_fixture_accepts_signed_exact_bytes() {
        use base64::Engine;
        use std::{env, fs, path::PathBuf};
        let root = PathBuf::from(
            env::var("AKULA_SIGNED_CANDIDATE_TEST_ROOT")
                .expect("Windows Minisign fixture root required by CI"),
        );
        let manifest = fs::read(root.join("manifest-windows.json")).unwrap();
        let signature = base64::engine::general_purpose::STANDARD
            .encode(fs::read(root.join("manifest-windows.minisig")).unwrap());
        let key = base64::engine::general_purpose::STANDARD
            .encode(fs::read(root.join("publisher.pub")).unwrap());
        let wrong_key = base64::engine::general_purpose::STANDARD
            .encode(fs::read(root.join("other.pub")).unwrap());
        let payload = fs::read(root.join("payload.NSIS")).unwrap();

        let offer = signed_offer_with_trusted_key(
            &manifest, &signature, &key,
            TARGET_WINDOWS_NSIS, "0.3.9",
        ).expect("the exact signed Windows metadata must authenticate")
            .expect("newer Windows release expected");
        assert_eq!(offer.version, "0.3.10");
        assert_eq!(offer.size, payload.len() as u64);
        assert_eq!(offer.sha256, digest_hex(&payload));

        let admitted = admit_with_trusted_key(
            &manifest, &signature, payload.clone(), &key,
            TARGET_WINDOWS_NSIS, "0.3.9",
        ).expect("real Minisign-signed Windows installer bytes must authenticate");
        assert_eq!(admitted.bytes(), payload.as_slice());
        assert_eq!(admitted.version(), "0.3.10");
        assert_eq!(admitted.sha256(), digest_hex(&payload));

        assert!(signed_offer_with_trusted_key(
            &manifest, &signature, &wrong_key,
            TARGET_WINDOWS_NSIS, "0.3.9",
        ).unwrap_err().contains("authentication failed"));
        assert!(signed_offer_with_trusted_key(
            &manifest, &signature, &key,
            TARGET_LINUX_APPIMAGE, "0.3.9",
        ).is_err(), "Windows-only signed bytes must not authorize a Linux offer");

        let mut changed_bytes = payload.clone();
        changed_bytes[0] ^= 1;
        assert!(admit_with_trusted_key(
            &manifest, &signature, changed_bytes, &key,
            TARGET_WINDOWS_NSIS, "0.3.9",
        ).unwrap_err().contains("downloaded bytes"));
        assert!(admit_with_trusted_key(
            &manifest, &signature, payload.clone(), &wrong_key,
            TARGET_WINDOWS_NSIS, "0.3.9",
        ).unwrap_err().contains("authentication failed"));
        let mut changed_manifest = manifest.clone();
        changed_manifest.push(b' ');
        assert!(admit_with_trusted_key(
            &changed_manifest, &signature, payload.clone(), &key,
            TARGET_WINDOWS_NSIS, "0.3.9",
        ).unwrap_err().contains("authentication failed"));
        assert!(admit_with_trusted_key(
            &manifest, &signature, payload, &key,
            TARGET_WINDOWS_NSIS, "0.3.10",
        ).unwrap_err().contains("not strictly newer"));
        println!("AKULA_WINDOWS_REAL_MINISIGN_ADMISSION_PASS correct_key=1 exact_nsis=1 wrong_key=0 downgrade=0");
    }

    #[test]
    fn production_admission_refuses_before_parse_without_publisher_root() {
        let result = admit(b"{}", "", b"any bytes".to_vec());
        assert!(result.unwrap_err().contains("channel remains disabled"));
        let failed = admit_with_trusted_key(
            b"{}", "", b"any bytes".to_vec(),
            "", TARGET_LINUX_APPIMAGE, "0.3.9");
        assert!(failed.unwrap_err().contains("publisher key is not installed"));
    }
