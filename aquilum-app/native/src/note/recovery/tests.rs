    use super::*;

    fn digest(path: &Path) -> String {
        blake3::hash(&fs::read(path).unwrap()).to_hex().to_string()
    }

    #[test]
    fn corrupt_record_with_u32_max_payload_length_is_rejected() {
        let mut bytes = MAGIC.to_vec();
        bytes.extend_from_slice(&u32::MAX.to_le_bytes());
        bytes.extend_from_slice(&[0; 32]);
        assert!(decode(&bytes).is_err());
    }

    fn hundred_thousand_unicode_lines() -> String {
        use std::fmt::Write as _;
        let mut body = String::with_capacity(8_000_000);
        for index in 0..100_000 {
            writeln!(body, "row-{index:06} — восстановить Unicode 🐱漢字 — abcdefghijklmnopqrstuvwxyz").unwrap();
        }
        body
    }

    #[test]
    fn abrupt_child_exit_with_large_unicode_shadow() {
        let Ok(data) = std::env::var("AKULA_DESK15_LARGE_CHILD_DATA") else { return };
        let vault = PathBuf::from(std::env::var("AKULA_DESK15_LARGE_CHILD_VAULT").unwrap());
        let workspace = Uuid::parse_str(&std::env::var("AKULA_DESK15_LARGE_CHILD_ID").unwrap()).unwrap();
        let doc = vault.join("huge.md");
        stage(Path::new(&data), &vault, workspace, &doc, &digest(&doc), 88,
            &hundred_thousand_unicode_lines()).unwrap();
        std::process::exit(49);
    }

    #[test]
    fn hundred_thousand_unicode_lines_survive_crash_without_original_overwrite() {
        use std::process::Command;
        let (data, vault, doc) = test_note_fixture("huge.md", "original source");
        let workspace = Uuid::new_v4();
        let child = Command::new(std::env::current_exe().unwrap())
            .arg("abrupt_child_exit_with_large_unicode_shadow")
            .arg("--nocapture")
            .env("AKULA_DESK15_LARGE_CHILD_DATA", data.path())
            .env("AKULA_DESK15_LARGE_CHILD_VAULT", vault.path())
            .env("AKULA_DESK15_LARGE_CHILD_ID", workspace.to_string())
            .status().unwrap();
        assert_eq!(child.code(), Some(49));
        assert_eq!(fs::read_to_string(&doc).unwrap(), "original source");
        let candidate = inspect(data.path(), vault.path(), workspace, &doc).unwrap().unwrap();
        let expected = hundred_thousand_unicode_lines();
        assert_eq!(candidate.body.len(), expected.len());
        assert_eq!(blake3::hash(candidate.body.as_bytes()), blake3::hash(expected.as_bytes()));
        assert_eq!(candidate.body, expected);
        assert!(!candidate.already_saved);
        assert!(!candidate.source_changed);
    }

    #[test]
    fn oversized_unicode_body_is_rejected_without_publishing_shadow() {
        let (data, vault, doc) = test_note_fixture("oversized.md", "original source");
        let id = Uuid::new_v4();
        let oversized = "x".repeat(MAX_TEXT + 1);
        assert!(stage(data.path(), vault.path(), id, &doc, &digest(&doc), 1, &oversized).is_err());
        assert_eq!(fs::read_to_string(doc).unwrap(), "original source");
        assert!(fs::read_dir(data.path()).unwrap().next().is_none());
    }

    #[test]
    fn snapshot_count_admission_never_strands_an_existing_draft() {
        let (data, vault, doc) = test_note_fixture("admission.md", "confirmed");
        let workspace = Uuid::new_v4();
        let baseline = digest(&doc);
        for revision in 1..=MAX_RECORDS {
            stage(data.path(), vault.path(), workspace, &doc, &baseline,
                revision as u64, &format!("draft-{revision}")).unwrap();
        }
        let backup = inspect(data.path(), vault.path(), workspace, &doc).unwrap().unwrap();
        assert_eq!(backup.revision, MAX_RECORDS as u64);
        assert!(stage(data.path(), vault.path(), workspace, &doc, &baseline,
            MAX_RECORDS as u64 + 1, "too many").is_err());
        let held = inspect(data.path(), vault.path(), workspace, &doc).unwrap().unwrap();
        assert_eq!(held.revision, MAX_RECORDS as u64);
        assert_eq!(held.body, format!("draft-{MAX_RECORDS}"));
        assert_eq!(fs::read_to_string(&doc).unwrap(), "confirmed");
    }

    #[test]
    fn superseded_cleanup_refuses_a_corrupted_newer_record() {
        let (data, vault, doc) = test_note_fixture("superseded.md", "confirmed");
        let workspace = Uuid::new_v4();
        let baseline = digest(&doc);
        let older = stage(data.path(), vault.path(), workspace, &doc, &baseline, 1, "old").unwrap();
        let newer = stage(data.path(), vault.path(), workspace, &doc, &baseline, 2, "new").unwrap();
        fs::write(&newer, b"corrupted").unwrap();
        assert!(retire_superseded(data.path(), vault.path(), workspace, &doc, 1, 2).is_err());
        assert!(older.exists(), "a corrupt successor cannot justify removing the old draft");
        assert_eq!(fs::read_to_string(&doc).unwrap(), "confirmed");
    }

    #[test]
    fn two_tabs_keep_utf8_drafts_without_touching_the_source() {
        let data = tempfile::tempdir().unwrap();
        let vault = tempfile::tempdir().unwrap();
        let workspace = Uuid::new_v4();
        let a = vault.path().join("one.md");
        let b = vault.path().join("two.md");
        fs::write(&a, "first").unwrap();
        fs::write(&b, "second").unwrap();
        stage(data.path(), vault.path(), workspace, &a, &digest(&a), 1, "новое 😀").unwrap();
        stage(data.path(), vault.path(), workspace, &b, &digest(&b), 2, "другое 🌐").unwrap();
        assert_eq!(inspect(data.path(), vault.path(), workspace, &a).unwrap().unwrap().body, "новое 😀");
        assert_eq!(inspect(data.path(), vault.path(), workspace, &b).unwrap().unwrap().body, "другое 🌐");
        assert_eq!(fs::read_to_string(&a).unwrap(), "first");
        assert_eq!(fs::read_to_string(&b).unwrap(), "second");
        assert!(inspect(data.path(), vault.path(), Uuid::new_v4(), &a).unwrap().is_none());
    }

    #[test]
    fn refuses_corruption_and_same_revision_overwrite() {
        let (data, vault, doc) = test_note_fixture("note.md", "base");
        let id = Uuid::new_v4();
        let base = digest(&doc);
        let path = stage(data.path(), vault.path(), id, &doc, &base, 7, "draft").unwrap();
        assert!(stage(data.path(), vault.path(), id, &doc, &base, 7, "different").is_err());
        assert_eq!(inspect(data.path(), vault.path(), id, &doc).unwrap().unwrap().body, "draft");
        fs::write(path, "partial").unwrap();
        assert!(inspect(data.path(), vault.path(), id, &doc).is_err());
        assert_eq!(fs::read_to_string(doc).unwrap(), "base");
    }

    #[test]
    fn changed_source_remains_held_until_exact_disk_bytes_and_revision() {
        let (data, vault, doc) = test_note_fixture("note.md", "base");
        let id = Uuid::new_v4();
        stage(data.path(), vault.path(), id, &doc, &digest(&doc), 9, "draft").unwrap();
        fs::write(&doc, "external").unwrap();
        let state = inspect(data.path(), vault.path(), id, &doc).unwrap().unwrap();
        assert!(state.source_changed && !state.already_saved);
        assert!(!clear_after_verified_save(data.path(), vault.path(), id, &doc, 9).unwrap());
        fs::write(&doc, "draft").unwrap();
        assert!(!clear_after_verified_save(data.path(), vault.path(), id, &doc, 8).unwrap());
        assert!(clear_after_verified_save(data.path(), vault.path(), id, &doc, 9).unwrap());
        assert!(inspect(data.path(), vault.path(), id, &doc).unwrap().is_none());
    }

    #[test]
    fn acknowledged_newest_revision_prunes_stale_drafts_without_losing_source() {
        let (data, vault, doc) = test_note_fixture("multi.md", "base");
        let id = Uuid::new_v4();
        let baseline = digest(&doc);
        stage(data.path(), vault.path(), id, &doc, &baseline, 41, "first").unwrap();
        stage(data.path(), vault.path(), id, &doc, &baseline, 42, "second").unwrap();
        fs::write(&doc, "second").unwrap();
        assert!(!clear_after_verified_save(data.path(), vault.path(), id, &doc, 41).unwrap());
        assert!(clear_after_verified_save(data.path(), vault.path(), id, &doc, 42).unwrap());
        assert!(inspect(data.path(), vault.path(), id, &doc).unwrap().is_none());
        assert_eq!(fs::read_to_string(doc).unwrap(), "second");
    }

    #[test]
    fn corrupt_older_revision_blocks_cleanup_without_deleting_newest() {
        let (data, vault, doc) = test_note_fixture("multi.md", "base");
        let id = Uuid::new_v4();
        let baseline = digest(&doc);
        let old = stage(data.path(), vault.path(), id, &doc, &baseline, 41, "first").unwrap();
        let new = stage(data.path(), vault.path(), id, &doc, &baseline, 42, "second").unwrap();
        fs::write(&old, b"truncated").unwrap();
        fs::write(&doc, "second").unwrap();
        assert!(clear_after_verified_save(data.path(), vault.path(), id, &doc, 42).is_err());
        assert!(new.exists(), "latest approved snapshot must survive a corrupt older record");
        assert_eq!(fs::read_to_string(doc).unwrap(), "second");
    }

    // This child intentionally bypasses all destructors and shutdown hooks.
    #[test]
    fn abrupt_child_exit_after_snapshot_sync() {
        let Ok(data) = std::env::var("AKULA_DESK15_CRASH_CHILD_DATA") else { return };
        let vault = PathBuf::from(std::env::var("AKULA_DESK15_CRASH_CHILD_VAULT").unwrap());
        let workspace = Uuid::parse_str(&std::env::var("AKULA_DESK15_CRASH_CHILD_ID").unwrap()).unwrap();
        let doc = vault.join("unsaved.md");
        stage(Path::new(&data), &vault, workspace, &doc, &digest(&doc), 87, "unsaved 😀\nline two").unwrap();
        std::process::exit(37);
    }

    #[test]
    fn synced_snapshot_survives_forced_process_exit_without_touching_file() {
        use std::process::Command;
        let (data, vault, doc) = test_note_fixture("unsaved.md", "last disk version");
        let id = Uuid::new_v4();
        let status = Command::new(std::env::current_exe().unwrap())
            .arg("abrupt_child_exit_after_snapshot_sync")
            .arg("--nocapture")
            .env("AKULA_DESK15_CRASH_CHILD_DATA", data.path())
            .env("AKULA_DESK15_CRASH_CHILD_VAULT", vault.path())
            .env("AKULA_DESK15_CRASH_CHILD_ID", id.to_string())
            .status()
            .unwrap();
        assert_eq!(status.code(), Some(37), "child must skip graceful shutdown");
        assert_eq!(fs::read_to_string(&doc).unwrap(), "last disk version");
        let restored = inspect(data.path(), vault.path(), id, &doc).unwrap().unwrap();
        assert_eq!(restored.revision, 87);
        assert_eq!(restored.body, "unsaved 😀\nline two");
        assert!(!restored.source_changed);
        assert!(!restored.already_saved);
    }

    #[test]
    fn abrupt_child_exit_with_two_unsaved_tabs() {
        let Ok(data) = std::env::var("AKULA_DESK15_TWO_TAB_CHILD_DATA") else { return };
        let vault = PathBuf::from(std::env::var("AKULA_DESK15_TWO_TAB_CHILD_VAULT").unwrap());
        let workspace = Uuid::parse_str(&std::env::var("AKULA_DESK15_TWO_TAB_CHILD_WORKSPACE").unwrap()).unwrap();
        for (name, revision, body) in [
            ("one.md", 81, "first tab 😀"),
            ("two.md", 82, "second tab 漢字"),
        ] {
            let path = vault.join(name);
            stage(Path::new(&data), &vault, workspace, &path, &digest(&path), revision, body).unwrap();
        }
        std::process::exit(47);
    }

    #[test]
    fn two_unsaved_tabs_survive_abrupt_process_exit_without_overwriting_sources() {
        use std::process::Command;
        let data = tempfile::tempdir().unwrap();
        let vault = tempfile::tempdir().unwrap();
        let workspace = Uuid::new_v4();
        for (name, original) in [("one.md", "disk one"), ("two.md", "disk two")] {
            fs::write(vault.path().join(name), original).unwrap();
        }
        let child = Command::new(std::env::current_exe().unwrap())
            .arg("abrupt_child_exit_with_two_unsaved_tabs")
            .arg("--nocapture")
            .env("AKULA_DESK15_TWO_TAB_CHILD_DATA", data.path())
            .env("AKULA_DESK15_TWO_TAB_CHILD_VAULT", vault.path())
            .env("AKULA_DESK15_TWO_TAB_CHILD_WORKSPACE", workspace.to_string())
            .status().unwrap();
        assert_eq!(child.code(), Some(47));
        for (name, original, draft) in [
            ("one.md", "disk one", "first tab 😀"),
            ("two.md", "disk two", "second tab 漢字"),
        ] {
            let path = vault.path().join(name);
            assert_eq!(fs::read_to_string(&path).unwrap(), original);
            let record = inspect(data.path(), vault.path(), workspace, &path).unwrap().unwrap();
            assert_eq!(record.body, draft);
            assert!(!record.source_changed);
            assert!(!record.already_saved);
        }
    }

    #[test]
    #[cfg(unix)]
    fn symlinked_recovery_bucket_is_refused_without_writing_outside_appdata() {
        use std::os::unix::fs::symlink;
        let data = tempfile::tempdir().unwrap();
        let vault = tempfile::tempdir().unwrap();
        let outside = tempfile::tempdir().unwrap();
        let doc = vault.path().join("note.md");
        fs::write(&doc, "base").unwrap();
        symlink(outside.path(), data.path().join("akula-note-recovery-v1")).unwrap();
        assert!(stage(data.path(), vault.path(), Uuid::new_v4(), &doc, &digest(&doc), 1, "draft").is_err());
        assert_eq!(fs::read_dir(outside.path()).unwrap().count(), 0);
    }

    #[test]
    fn outside_vault_and_symlink_document_are_rejected() {
        let data = tempfile::tempdir().unwrap();
        let vault = tempfile::tempdir().unwrap();
        let other = tempfile::tempdir().unwrap();
        let doc = other.path().join("other.md");
        fs::write(&doc, "outside").unwrap();
        assert!(stage(data.path(), vault.path(), Uuid::new_v4(), &doc, &digest(&doc), 1, "bad").is_err());
        #[cfg(unix)]
        {
            use std::os::unix::fs::symlink;
            let link = vault.path().join("link.md");
            symlink(&doc, &link).unwrap();
            assert!(stage(data.path(), vault.path(), Uuid::new_v4(), &link, &digest(&doc), 1, "bad").is_err());
        }
    }
