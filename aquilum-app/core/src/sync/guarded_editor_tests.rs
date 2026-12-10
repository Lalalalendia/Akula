    use super::*;
    use super::super::{
        filegate_lock_custody::scoped_leaf, filegate_lock_probe::{PinnedProbeRoot, LOCK_NAME},
        OperationId, S3ConnectionProfile, S3HeadPointerV1, S3ManifestV1,
        S3Keyspace, S3VerifiedHead, VaultId,
    };
    use crate::app_core::{Core, CoreEvent};
    use crate::files::error::FileCommandError;
    use crate::files::gate;
    use crate::history::service::HistoryFault;
    use std::sync::Arc;


    fn verified_fixture(
        namespace: &S3Keyspace, bucket: &str, etag: &str,
    ) -> (S3ConnectionProfile, S3VerifiedHead) {
        let profile = S3ConnectionProfile {
            bucket: bucket.into(),
            region: "us-east-1".into(),
            endpoint: Some("http://127.0.0.1:9000".into()),
            force_path_style: true,
        };
        let manifest = S3ManifestV1::new(
            namespace, OperationId::new(), 1, None, vec![],
        ).unwrap();
        let pointer = S3HeadPointerV1::new(
            namespace, 1, manifest.manifest_id,
            &manifest.digest(namespace).unwrap(), None,
        ).unwrap();
        (profile, S3VerifiedHead {
            pointer, manifest, etag: etag.into(),
        })
    }

    #[test]
    fn prepared_prewrite_without_activated_custody_cannot_use_legacy_gate() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path().join("workspace");
        let data = temp.path().join("appdata");
        fs::create_dir_all(&root).unwrap();
        fs::create_dir_all(&data).unwrap();
        let root = crate::search::paths::canonical_path(&root);
        let path = root.join("NoRoute.md");
        fs::write(&path, b"previous").unwrap();
        let core = Core::open(&data, Arc::new(|_: CoreEvent| {}));
        core.ui_state.resolve_workspace(root.to_str().unwrap(), 1).unwrap();
        core.documents.arm_durable_intents_for_root(&root).unwrap();
        let before = blake3::hash(b"previous").to_hex().to_string();
        core.documents.test_seed_guarded_intent(&core, &path, &before, "new text");
        let denied = gate::write(
            &core, &path, "new text", Some(&before), Source::Me, None,
        );
        assert!(matches!(denied, Err(FileCommandError::Task { .. })));
        assert_eq!(fs::read(&path).unwrap(), b"previous");
        assert!(!live_attempt_matches(
            core.guarded_instance_nonce, &path, &before,
            &blake3::hash(b"new text").to_hex().to_string(),
        ), "failed route selection must consume the one-shot ticket");
        // The FULL-synced record is still present for restart/review.
        assert!(core.documents.require_matching_durable_intent(
            &path, &before, &blake3::hash(b"new text").to_hex().to_string(),
        ).is_ok());
    }

    #[test]
    fn optin_file_gate_requires_durable_document_intent_and_pinned_os_lock() {
        let temp = tempfile::tempdir().unwrap();
        let vault = temp.path().join("vault");
        let data = temp.path().join("appdata");
        fs::create_dir_all(&vault).unwrap();
        fs::create_dir_all(&data).unwrap();
        let vault = crate::search::paths::canonical_path(&vault);
        let note = vault.join("Shared.md");
        fs::write(&note, b"original").unwrap();
        let mismatch_note = vault.join("Mismatch.md");
        fs::write(&mismatch_note, b"mismatch original").unwrap();
        let lock_note = vault.join("Lock.md");
        fs::write(&lock_note, b"lock original").unwrap();
        let core = Core::open(&data, Arc::new(|_: CoreEvent| {}));
        core.ui_state.resolve_workspace(vault.to_str().unwrap(), 1).unwrap();

        let root_id = PinnedProbeRoot::open(&vault).unwrap().identity();
        let scope = temp.path().join("external").join(scoped_leaf(root_id));
        fs::create_dir_all(&scope).unwrap();
        let lock = scope.join(LOCK_NAME);
        fs::write(&lock, b"stable existing OS lock").unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(&scope, fs::Permissions::from_mode(0o700)).unwrap();
            fs::set_permissions(&lock, fs::Permissions::from_mode(0o600)).unwrap();
        }
        // macOS tempfile paths often use /var -> /private/var.
        // The production custody gate correctly rejects aliased ancestors;
        // canonicalize the fixture's pre-existing scope, never the gate.
        #[cfg(unix)]
        let scope = fs::canonicalize(&scope).unwrap();
        let namespace = S3Keyspace::new("akula/optin-editor", VaultId::new()).unwrap();
        let (profile, verified) = verified_fixture(&namespace, "akula-guarded-editor-test", "\"test-only-etag\"");
        let profile_db = data.join("registered-s3.sqlite");
        let custody_db = data.join("custody.sqlite");
        {
            let admission = RegisteredReadAdmission::open(&core, &vault).unwrap();
            let mut profiles = SqliteRegisteredS3Bindings::open(&admission, &profile_db).unwrap();
            profiles.bind_existing_verified_s3(
                &admission, "optin-editor", &profile, &namespace, &verified,
            ).unwrap();
            let mut custody = SqliteCustodyIdentityStore::open(&admission, &custody_db).unwrap();
            custody.bind_registered_s3(&admission, &profiles, &scope).unwrap();
        }
        // An already-open CRDT editor cannot be switched mid-save to the
        // guarded route: its unsent in-memory changes have not been fenced.
        core.documents.open(&core, &note, 0).unwrap();
        assert!(activate_registered_s3_editor(
            &core, &vault, &profile_db, &custody_db, &scope,
        ).is_err(), "live editor admission must refuse activation");

        // Even while another thread owns the primary File Gate, a live
        // DocumentHub session must cause immediate refusal. Acquiring Gate
        // BEFORE checking sessions creates an ABBA deadlock with save_entry.
        let gate_held_with_editor = core.file_mutation_guard().unwrap();
        let (blocked_tx, blocked_rx) = std::sync::mpsc::channel();
        let other_core = Arc::clone(&core);
        let root_arg = vault.clone();
        let profile_arg = profile_db.clone();
        let custody_arg = custody_db.clone();
        let scope_arg = scope.clone();
        let rejected = std::thread::spawn(move || {
            let reply = activate_registered_s3_editor(
                &other_core, &root_arg, &profile_arg, &custody_arg, &scope_arg,
            );
            blocked_tx.send(reply.is_err()).unwrap();
        });
        assert!(blocked_rx.recv_timeout(std::time::Duration::from_secs(10)).unwrap(),
            "activation waited on File Gate while holding a live editor");
        rejected.join().unwrap();
        drop(gate_held_with_editor);
        core.documents.release(&core, &note);

        // Real activation must wait until an already-entered, ordinary File
        // Gate critical section has fully released PROCESS_FILE_MUTATIONS.
        // A concurrent opt-in cannot flip the participant flag mid-primary
        // write or install the guarded route before the in-flight gate exits.
        let in_flight_primary = core.file_mutation_guard().unwrap();
        let (started_tx, started_rx) = std::sync::mpsc::channel();
        let (finished_tx, finished_rx) = std::sync::mpsc::channel();
        let concurrent_core = Arc::clone(&core);
        let concurrent_root = vault.clone();
        let concurrent_profile = profile_db.clone();
        let concurrent_custody = custody_db.clone();
        let concurrent_scope = scope.clone();
        let enrollment = std::thread::spawn(move || {
            started_tx.send(()).unwrap();
            let enrolled = activate_registered_s3_editor(
                &concurrent_core, &concurrent_root, &concurrent_profile,
                &concurrent_custody, &concurrent_scope,
            );
            finished_tx.send(enrolled).unwrap();
        });
        started_rx.recv().unwrap();
        assert!(finished_rx.recv_timeout(std::time::Duration::from_millis(60)).is_err(),
            "activation passed while an ordinary File Gate operation owned the mutex");
        assert!(!core.documents.requires_guarded_participant_hold(),
            "enrollment exposed participant HOLD before its Gate barrier");
        drop(in_flight_primary);
        let activated = finished_rx.recv_timeout(std::time::Duration::from_secs(20))
            .expect("activation could not finish after releasing the existing File Gate");
        assert!(activated.is_ok(), "enrollment after Gate quiescence: {activated:?}");
        enrollment.join().unwrap();
        assert!(core.documents.requires_guarded_participant_hold());

        // The external writer still works through its one-shot + persisted
        // intent. Direct history labels and retention are denied under HOLD.
        assert!(core.history.maintain_retention(&vault, 30).is_err());

        let first = "first guarded edit ".repeat(90);
        let hash = blake3::hash(b"original").to_hex().to_string();
        let without_intent = gate::write(
            &core, &note, &first, Some(&hash), Source::Me, None,
        );
        assert!(matches!(without_intent, Err(FileCommandError::Task { .. })),
            "native/MCP File Gate must not bypass the durable prewrite journal");
        assert_eq!(fs::read(&note).unwrap(), b"original");

        let mismatch_hash = blake3::hash(b"mismatch original").to_hex().to_string();
        core.documents.test_seed_guarded_intent(
            &core, &mismatch_note, &mismatch_hash, "allowed content",
        );
        let wrong_attempt = gate::write(
            &core, &mismatch_note, "other text", Some(&mismatch_hash), Source::Me, None,
        );
        assert!(matches!(wrong_attempt, Err(FileCommandError::Task { .. })),
            "a one-shot ticket for different content cannot authorize mutation");
        assert_eq!(fs::read(&mismatch_note).unwrap(), b"mismatch original");

        core.documents.test_seed_guarded_intent(&core, &note, &hash, &first);
        let result = gate::write(&core, &note, &first, Some(&hash), Source::Me, None);
        assert!(result.is_ok(), "guarded note write with exact intent: {result:?}");
        assert_eq!(fs::read_to_string(&note).unwrap(), first);
        assert!(core.history.page(&|| vec![vault.clone()], &note, 0, 8).total > 0);
        // In production DocumentSession removes this exact ticket only AFTER
        // HistoryService and durable sync-point confirmation.
        core.documents.test_confirm_guarded_intent(&note, &hash, &first);

        let current = blake3::hash(first.as_bytes()).to_hex().to_string();
        core.history.fail_once(HistoryFault::CreateVersion);
        let second = "second guarded edit ".repeat(90);
        core.documents.test_seed_guarded_intent(&core, &note, &current, &second);
        let ambiguous = gate::write(
            &core, &note, &second, Some(&current), Source::Me, None,
        );
        assert!(matches!(ambiguous, Err(FileCommandError::NeedsReview { .. })),
            "history failure must never acknowledge an uncertain writer: {ambiguous:?}");
        assert_eq!(fs::read_to_string(&note).unwrap(), second);
        // Its durable SQLite intent is still pending. The consumed ephemeral
        // permit must NOT authorize any replay, even with identical digests.
        let stale = gate::write(&core, &note, &second, Some(&current), Source::Me, None);
        assert!(matches!(stale, Err(FileCommandError::Task { .. })),
            "stale SQLite intent after uncertain result must not be reusable");

        // A changed inode under the same lock name cannot turn a registered
        // editor write into an ordinary unguarded File Gate write.
        let old = scope.join("retained-old-lock");
        fs::rename(&lock, &old).unwrap();
        fs::write(&lock, b"replaced lock").unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(&lock, fs::Permissions::from_mode(0o600)).unwrap();
        }
        let lock_hash = blake3::hash(b"lock original").to_hex().to_string();
        core.documents.test_seed_guarded_intent(&core, &lock_note, &lock_hash, "lock change");
        let denied = gate::write(
            &core, &lock_note, "lock change", Some(&lock_hash), Source::Me, None,
        );
        assert!(matches!(denied, Err(FileCommandError::Task { .. })));
        assert_eq!(fs::read(&lock_note).unwrap(), b"lock original");
        assert_eq!(fs::read(&old).unwrap(), b"stable existing OS lock");
    }

    /// Real second OS process, not a synthetic second Core in one address
    /// space. The parent test provisions and enrolls through editor activation.
    #[test]
    fn host_editor_second_process_child() {
        let Some(db) = std::env::var_os("AKULA_HOST_EDITOR_CHILD_DB") else {
            return;
        };
        let root = PathBuf::from(std::env::var_os("AKULA_HOST_EDITOR_CHILD_ROOT").unwrap());
        let app_b = PathBuf::from(std::env::var_os("AKULA_HOST_EDITOR_CHILD_APPDATA").unwrap());
        let report = PathBuf::from(std::env::var_os("AKULA_HOST_EDITOR_CHILD_REPORT").unwrap());
        let core = Core::open_with_installed_host(
            &app_b, Path::new(&db), Arc::new(|_: CoreEvent| {}),
        );
        core.ui_state.resolve_workspace(root.to_str().unwrap(), 1).unwrap();
        let note = root.join("Original.md");
        let overwritten = gate::write(
            &core, &note, "FORBIDDEN", None, Source::Me, None,
        ).is_ok();
        let created = gate::create(
            &core, &root.join("Foreign.md"), "FORBIDDEN", Source::Me, None,
        ).is_ok();
        let direct_history = core.history.try_saved(
            &|| core.known_roots(), &note,
            crate::history::NoteWrite {
                disk_before: None, text: "FORBIDDEN",
                hash: "invalid", source: Source::Me, name: None,
            },
        ).is_ok();
        fs::write(report, format!("{overwritten}|{created}|{direct_history}")).unwrap();
    }

    /// S3 activation must itself publish host-wide enrollment. Merely
    /// inserting into DocumentHub's private appdata would leave Core B free
    /// to write the same physical vault through the shared host epoch.
    #[test]
    fn verified_editor_activation_enrolls_shared_host_before_other_appdata_can_write() {
        use super::super::host_custody_registry::{
            PhysicalObjectId, SharedHostCustodyRegistry,
        };
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path().join("vault");
        let app_a = temp.path().join("app-a");
        let app_b = temp.path().join("app-b");
        let shared = temp.path().join("installed-host");
        for dir in [&root, &app_a, &app_b, &shared] {
            fs::create_dir_all(dir).unwrap();
        }
        let root = fs::canonicalize(&root).unwrap();
        let original = root.join("Original.md");
        fs::write(&original, b"unchanged").unwrap();
        let host_db = shared.join("custody.sqlite");
        let installer = SharedHostCustodyRegistry::provision_new(
            &host_db, &[root.as_path(), app_a.as_path(), app_b.as_path()],
        ).unwrap();
        drop(installer);

        let core_a = Core::open_with_installed_host(
            &app_a, &host_db, Arc::new(|_: CoreEvent| {}),
        );
        core_a.ui_state.resolve_workspace(root.to_str().unwrap(), 1).unwrap();
        let root_id = PinnedProbeRoot::open(&root).unwrap().identity();
        let scope = temp.path().join("external").join(scoped_leaf(root_id));
        fs::create_dir_all(&scope).unwrap();
        let lock = scope.join(LOCK_NAME);
        fs::write(&lock, b"existing OS lock").unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(&scope, fs::Permissions::from_mode(0o700)).unwrap();
            fs::set_permissions(&lock, fs::Permissions::from_mode(0o600)).unwrap();
        }
        let scope = fs::canonicalize(scope).unwrap();
        let namespace = S3Keyspace::new("akula/host-editor-enrollment", VaultId::new()).unwrap();
        let (profile, head) = verified_fixture(&namespace, "akula-host-enrollment-fixture", "\"test-host-enrollment\"");
        let profile_db = app_a.join("s3-profile.sqlite");
        let custody_db = app_a.join("local-custody.sqlite");
        {
            let admission = RegisteredReadAdmission::open(&core_a, &root).unwrap();
            let mut profiles = SqliteRegisteredS3Bindings::open(
                &admission, &profile_db,
            ).unwrap();
            profiles.bind_existing_verified_s3(
                &admission, "host-editor", &profile, &namespace, &head,
            ).unwrap();
            let mut custody = SqliteCustodyIdentityStore::open(
                &admission, &custody_db,
            ).unwrap();
            custody.bind_registered_s3(&admission, &profiles, &scope).unwrap();
        }

        // A itself performs the live activation. NO explicit host.enroll()
        // may appear in this test: that would hide the original bug.
        activate_registered_s3_editor(
            &core_a, &root, &profile_db, &custody_db, &scope,
        ).unwrap();
        assert!(core_a.documents.requires_guarded_participant_hold());
        const CHILD: &str =
            "sync::guarded_editor::tests::host_editor_second_process_child";
        let report = temp.path().join("different-process-result.txt");
        let process = std::process::Command::new(std::env::current_exe().unwrap())
            .arg("--exact").arg(CHILD).arg("--nocapture")
            .env("AKULA_HOST_EDITOR_CHILD_DB", &host_db)
            .env("AKULA_HOST_EDITOR_CHILD_ROOT", &root)
            .env("AKULA_HOST_EDITOR_CHILD_APPDATA", &app_b)
            .env("AKULA_HOST_EDITOR_CHILD_REPORT", &report)
            .output().unwrap();
        assert!(process.status.success(),
            "independent appdata process failed: stdout={} stderr={}",
            String::from_utf8_lossy(&process.stdout),
            String::from_utf8_lossy(&process.stderr));
        assert!(String::from_utf8_lossy(&process.stdout).contains(
            "host_editor_second_process_child ... ok"
        ), "different-process fixture did not actually execute");
        assert_eq!(fs::read_to_string(&report).unwrap(), "false|false|false");
        let root_id = PinnedProbeRoot::open(&root).unwrap().identity();
        let readback = SharedHostCustodyRegistry::open_existing(&host_db).unwrap();
        let durable = readback.inspect(
            &root,
            PhysicalObjectId { device: root_id.0, file: root_id.1 },
        ).unwrap().expect("guarded editor activation must enroll shared host");
        assert_eq!(durable.vault_id, namespace.vault_id());
        assert_eq!(durable.profile_id, "host-editor");
        drop(readback);

        let core_b = Core::open_with_installed_host(
            &app_b, &host_db, Arc::new(|_: CoreEvent| {}),
        );
        core_b.ui_state.resolve_workspace(root.to_str().unwrap(), 1).unwrap();
        assert!(gate::write(
            &core_b, &original, "FORBIDDEN", None, Source::Me, None,
        ).is_err());
        let new_note = root.join("Foreign.md");
        assert!(gate::create(
            &core_b, &new_note, "FORBIDDEN", Source::Me, None,
        ).is_err());
        assert_eq!(fs::read(&original).unwrap(), b"unchanged");
        assert!(!new_note.exists());
    }

    #[test]
    fn missing_shared_host_database_refuses_s3_editor_activation() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path().join("vault");
        let appdata = temp.path().join("appdata");
        for dir in [&root, &appdata] {
            fs::create_dir_all(dir).unwrap();
        }
        let root = fs::canonicalize(root).unwrap();
        let host_db = temp.path().join("no-installed-ledger.sqlite");
        let core = Core::open_with_installed_host(
            &appdata, &host_db, Arc::new(|_: CoreEvent| {}),
        );
        core.ui_state.resolve_workspace(root.to_str().unwrap(), 1).unwrap();

        // All OTHER S3 binding and physical OS custody preconditions are
        // valid. The rejection must be caused by the missing shared ledger,
        // not a missing profile or malformed prewrite fixture.
        let root_id = PinnedProbeRoot::open(&root).unwrap().identity();
        let scope = temp.path().join("external").join(scoped_leaf(root_id));
        fs::create_dir_all(&scope).unwrap();
        let lock = scope.join(LOCK_NAME);
        fs::write(&lock, b"stable lock").unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(&scope, fs::Permissions::from_mode(0o700)).unwrap();
            fs::set_permissions(&lock, fs::Permissions::from_mode(0o600)).unwrap();
        }
        let scope = fs::canonicalize(scope).unwrap();
        let namespace = S3Keyspace::new("akula/missing-installed-ledger", VaultId::new()).unwrap();
        let (profile, head) = verified_fixture(&namespace, "akula-missing-host-fixture", "\"missing-ledger-test\"");
        let profile_db = appdata.join("registered-s3.sqlite");
        let custody_db = appdata.join("custody.sqlite");
        {
            let admission = RegisteredReadAdmission::open(&core, &root).unwrap();
            let mut profiles = SqliteRegisteredS3Bindings::open(
                &admission, &profile_db,
            ).unwrap();
            profiles.bind_existing_verified_s3(
                &admission, "missing-host", &profile, &namespace, &head,
            ).unwrap();
            let mut custody = SqliteCustodyIdentityStore::open(
                &admission, &custody_db,
            ).unwrap();
            custody.bind_registered_s3(&admission, &profiles, &scope).unwrap();
        }
        let failure = activate_registered_s3_editor(
            &core, &root, &profile_db, &custody_db, &scope,
        ).unwrap_err();
        assert!(
            format!("{failure:?}").contains("host custody enrollment HOLD"),
            "activation should fail specifically on absent installer ledger: {failure:?}"
        );
        assert!(!host_db.exists(), "activation must never provision host ledger");
        assert!(core.guarded_editors.lock().unwrap().is_empty(),
            "no guarded writer may become active without shared enrollment");
        let forbidden = root.join("NoFallback.md");
        assert!(gate::create(
            &core, &forbidden, "FORBIDDEN", Source::Me, None,
        ).is_err());
        assert!(!forbidden.exists());
    }
