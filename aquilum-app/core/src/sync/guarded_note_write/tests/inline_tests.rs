    use super::*;
    use crate::app_core::{Core, CoreEvent};
    use crate::history::service::HistoryFault;
    use crate::sync::filegate_custody_identity::SqliteCustodyIdentityStore;
    use crate::sync::filegate_lock_custody::scoped_leaf;
    use crate::sync::filegate_lock_probe::{PinnedProbeRoot, LOCK_NAME};
    use std::sync::Arc;

    #[test]
    fn guarded_note_write_denies_casefolded_private_history_namespace() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path().join("vault");
        fs::create_dir_all(&root).unwrap();
        // macOS exposes /var as a symlink to /private/var: compare physical,
        // canonical paths, not two different spellings of the same object.
        let root = fs::canonicalize(root).unwrap();
        let history = root.join(".aquilum").join("history");
        fs::create_dir_all(&history).unwrap();
        let protected = history.join("Protected.md");
        fs::write(&protected, b"immutable-internal-version").unwrap();
        let expected = blake3::hash(b"immutable-internal-version").to_hex().to_string();
        // Exact private path, NTFS case alias, and nested hidden history
        // names must be rejected BEFORE any protected file is opened.
        for relative in [
            ".aquilum/history/Protected.md",
            ".AQUILUM/history/Protected.md",
            ".AqUiLuM/history/Protected.md",
            "notes/.aquilum/Protected.md",
        ] {
            let path = SyncRelativePath::parse(relative).unwrap();
            assert!(existing_note(&root, &path, &expected, "forbidden").is_err(),
                "{relative} was accepted as an editable note");
            assert_eq!(fs::read(&protected).unwrap(), b"immutable-internal-version");
        }
        let note = root.join("Normal.md");
        fs::write(&note, b"normal user note").unwrap();
        let expected = blake3::hash(b"normal user note").to_hex().to_string();
        assert_eq!(
            existing_note(&root, &SyncRelativePath::parse("Normal.md").unwrap(),
                &expected, "ordinary edit").unwrap(),
            note,
            "deny the private namespace without blocking ordinary notes",
        );
    }

    #[test]
    fn guarded_note_write_delivers_history_event_only_after_os_unlock() {
        use std::sync::atomic::{AtomicBool, Ordering};
        let temp = tempfile::tempdir().unwrap();
        let data = temp.path().join("appdata");
        let selected_root = temp.path().join("vault");
        fs::create_dir_all(&selected_root).unwrap();
        fs::create_dir_all(&data).unwrap();
        let root = crate::search::paths::canonical_path(&selected_root);
        let note = root.join("Guarded.md");
        fs::write(&note, b"old note").unwrap();
        let physical = PinnedProbeRoot::open(&root).unwrap().identity();
        let scope = temp.path().join("external").join(scoped_leaf(physical));
        fs::create_dir_all(&scope).unwrap();
        let lock = scope.join(LOCK_NAME);
        fs::write(&lock, b"existing cooperative lock").unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(&scope, fs::Permissions::from_mode(0o700)).unwrap();
            fs::set_permissions(&lock, fs::Permissions::from_mode(0o600)).unwrap();
        }

        // Custody policy rejects aliased ancestors such as macOS /var.
        // Use the real scope path in both app-private binding and OS checks.
        #[cfg(unix)]
        let scope = fs::canonicalize(scope).unwrap();

        let seen = Arc::new(AtomicBool::new(false));
        let seen_from_callback = Arc::clone(&seen);
        let scope_from_callback = scope.clone();
        let core = Core::open(&data, Arc::new(move |event: CoreEvent| {
            if matches!(event, CoreEvent::NoteHistoryChanged(_)) {
                // A synchronous native host listener must be allowed to
                // start another custody operation without reentrant deadlock.
                let pinned = PinnedProbeRoot::open(&scope_from_callback).unwrap();
                let held = pinned.try_lock().unwrap();
                assert!(held.is_some(), "history event emitted under the held OS lock");
                seen_from_callback.store(true, Ordering::SeqCst);
            }
        }));
        core.ui_state.resolve_workspace(root.to_str().unwrap(), 1).unwrap();
        let admission = RegisteredReadAdmission::open(&core, &root).unwrap();
        let mut custody = SqliteCustodyIdentityStore::open(
            &admission, &data.join("custody.sqlite"),
        ).unwrap();
        let vault = VaultId::new();
        custody.bind_observed(&admission, vault, &scope).unwrap();

        let content = "changed guarded note and history ".repeat(100);
        let receipt = save_existing_note_under_custody(
            &admission, &custody, vault, &scope,
            &SyncRelativePath::parse("Guarded.md").unwrap(),
            &content, &blake3::hash(b"old note").to_hex().to_string(),
            Source::Me, Some("guarded-saved-version"),
        );
        assert!(receipt.is_ok(), "guarded CAS publication failed: {receipt:?}");
        assert_eq!(fs::read_to_string(&note).unwrap(), content);
        assert!(core.history.page(&|| vec![root.clone()], &note, 0, 8).total > 0);
        assert!(seen.load(Ordering::SeqCst),
            "HistoryService must publish its event after OS custody is released");
        assert_eq!(fs::read(&lock).unwrap(), b"existing cooperative lock");
    }

    #[test]
    fn guarded_note_write_requires_receipt_and_reports_history_failure_as_uncertain() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path().join("vault");
        let data = temp.path().join("appdata");
        fs::create_dir_all(&root).unwrap();
        fs::create_dir_all(&data).unwrap();
        let root = crate::search::paths::canonical_path(&root);
        let core = Core::open(&data, Arc::new(|_: CoreEvent| {}));
        core.ui_state.resolve_workspace(root.to_str().unwrap(), 1).unwrap();
        let note = root.join("Shared.md");
        fs::write(&note, b"original").unwrap();

        let physical = PinnedProbeRoot::open(&root).unwrap().identity();
        let scope = temp.path().join("external").join(scoped_leaf(physical));
        fs::create_dir_all(&scope).unwrap();
        let lock = scope.join(LOCK_NAME);
        fs::write(&lock, b"existing cooperative lock").unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(&scope, fs::Permissions::from_mode(0o700)).unwrap();
            fs::set_permissions(&lock, fs::Permissions::from_mode(0o600)).unwrap();
        }

        // Custody policy rejects aliased ancestors such as macOS /var.
        // Use the real scope path in both app-private binding and OS checks.
        #[cfg(unix)]
        let scope = fs::canonicalize(scope).unwrap();

        let admission = RegisteredReadAdmission::open(&core, &root).unwrap();
        let mut custody = SqliteCustodyIdentityStore::open(
            &admission, &data.join("custody.sqlite"),
        ).unwrap();
        let vault = VaultId::new();
        let relative = SyncRelativePath::parse("Shared.md").unwrap();
        let before = blake3::hash(b"original").to_hex().to_string();
        let content = "changed note text ".repeat(90);

        let denied = save_existing_note_under_custody(
            &admission, &custody, vault, &scope, &relative,
            &content, &before, Source::Me, Some("test"),
        );
        assert!(matches!(denied, Err(GuardedNoteWriteError::Denied(_))));
        assert_eq!(fs::read(&note).unwrap(), b"original");
        custody.bind_observed(&admission, vault, &scope).unwrap();

        // A failed *history* persistence is not a successful write ACK:
        // the primary bytes may already be visible and must be reviewed.
        core.history.fail_once(HistoryFault::CreateVersion);
        let result = save_existing_note_under_custody(
            &admission, &custody, vault, &scope, &relative,
            &content, &before, Source::Me, Some("test"),
        );
        assert!(matches!(result, Err(GuardedNoteWriteError::NeedsReview(_))));
        assert_eq!(fs::read_to_string(&note).unwrap(), content);
        assert_eq!(fs::read(&lock).unwrap(), b"existing cooperative lock");
    }

    #[cfg(unix)]
    #[test]
    fn guarded_note_write_rejects_symlink_and_hardlink_before_mutation() {
        use std::os::unix::fs::symlink;
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path().join("vault");
        fs::create_dir(&root).unwrap();
        let original = root.join("Original.md");
        let outside = temp.path().join("Outside.md");
        fs::write(&outside, b"original").unwrap();
        symlink(&outside, root.join("Linked.md")).unwrap();
        fs::hard_link(&outside, &original).unwrap();
        let hash = blake3::hash(b"original").to_hex().to_string();
        let content = "must not be written";
        for name in ["Linked.md", "Original.md"] {
            let checked = existing_note(
                &root, &SyncRelativePath::parse(name).unwrap(), &hash, content,
            );
            assert!(checked.is_err(), "{name}");
        }
        assert_eq!(fs::read(&outside).unwrap(), b"original");
    }

    #[test]
    fn p0g3c_rejects_foreign_core_and_note_before_primary_publication() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path().join("vault");
        let data_a = temp.path().join("appdata-a");
        let data_b = temp.path().join("appdata-b");
        for path in [&root, &data_a, &data_b] {
            fs::create_dir_all(path).unwrap();
        }
        let core_a = Core::open(&data_a, Arc::new(|_: CoreEvent| {}));
        let core_b = Core::open(&data_b, Arc::new(|_: CoreEvent| {}));
        let note = root.join("Bound.md");
        let foreign_note = root.join("Foreign.md");
        fs::write(&note, b"protected original").unwrap();
        fs::write(&foreign_note, b"protected original").unwrap();
        let hash = blake3::hash(b"protected original").to_hex().to_string();
        let permit = HeldCustodyHistoryPermit {
            core: &core_a,
            note: &note,
        };
        assert!(permit.binds_core_and_note(&core_a, &note));
        assert!(permit.binds_history_and_note(&core_a.history, &note));

        // White-box test for a future accidental cross-Core call: a forged
        // misplaced permit must never enter the primary writer or prewrite.
        let mut called = false;
        let wrong_core = gate::write_checked_history_with_prewrite(
            &permit, &core_b, &note, "forbidden", &hash,
            Source::External, None,
            || { called = true; Ok(()) },
        );
        assert!(matches!(
            wrong_core,
            Err(CheckedHistoryError::Primary(FileCommandError::Task { message }))
                if message == "held custody permit belongs to a different Core or note"
        ));
        assert!(!called, "wrong Core invoked primary prewrite");
        assert_eq!(fs::read(&note).unwrap(), b"protected original");

        let mut called = false;
        let wrong_note = gate::write_checked_history_with_prewrite(
            &permit, &core_a, &foreign_note, "forbidden", &hash,
            Source::External, None,
            || { called = true; Ok(()) },
        );
        assert!(matches!(
            wrong_note,
            Err(CheckedHistoryError::Primary(FileCommandError::Task { message }))
                if message == "held custody permit belongs to a different Core or note"
        ));
        assert!(!called, "wrong note invoked primary prewrite");
        assert_eq!(fs::read(&foreign_note).unwrap(), b"protected original");
    }

    #[test]
    fn p0g3c_history_rejects_foreign_instance_and_path_before_mutation() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path().join("vault");
        let data_a = temp.path().join("appdata-a");
        let data_b = temp.path().join("appdata-b");
        for path in [&root, &data_a, &data_b] {
            fs::create_dir_all(path).unwrap();
        }
        let core_a = Core::open(&data_a, Arc::new(|_: CoreEvent| {}));
        let core_b = Core::open(&data_b, Arc::new(|_: CoreEvent| {}));
        let note = root.join("Bound.md");
        let other_note = root.join("Other.md");
        fs::write(&note, b"protected original").unwrap();
        fs::write(&other_note, b"protected original").unwrap();
        let hash = blake3::hash(b"forbidden history snapshot").to_hex().to_string();
        let permit = HeldCustodyHistoryPermit {
            core: &core_a,
            note: &note,
        };
        fn note_write(hash: &str) -> crate::history::NoteWrite<'_> {
            crate::history::NoteWrite {
                disk_before: None,
                text: "forbidden history snapshot",
                hash,
                source: Source::External,
                name: None,
            }
        }
        let roots = || vec![root.clone()];
        let wrong_core = core_b.history.try_saved_with_custody(
            &permit, &roots, &note, note_write(&hash),
        );
        assert_eq!(wrong_core.unwrap_err().action, "custody history owner",
            "legacy custody must fail because of mismatched owner");
        let wrong_strict = core_b.history.try_saved_with_custody_verified_version(
            &permit, &roots, &note, note_write(&hash),
        );
        assert_eq!(wrong_strict.unwrap_err().action, "custody history owner",
            "strict proof must fail because of mismatched owner");
        let wrong_note = core_a.history.try_saved_with_custody(
            &permit, &roots, &other_note, note_write(&hash),
        );
        assert_eq!(wrong_note.unwrap_err().action, "custody history owner",
            "legacy custody must fail because of mismatched note");
        let strict_wrong_note = core_a.history.try_saved_with_custody_verified_version(
            &permit, &roots, &other_note, note_write(&hash),
        );
        assert_eq!(strict_wrong_note.unwrap_err().action, "custody history owner",
            "strict proof must fail because of mismatched note");
        assert_eq!(fs::read(&note).unwrap(), b"protected original");
        assert_eq!(fs::read(&other_note).unwrap(), b"protected original");
    }

