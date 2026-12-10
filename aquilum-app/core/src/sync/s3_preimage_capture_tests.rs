    use super::*;
    use super::super::{
        DocumentId, OperationIntent, RemoteGuard, RevisionId, S3HeadPointerV1,
        S3ManifestV1, S3VerifiedHead, SyncRelativePath, VaultId,
    };
    use super::super::filegate_lock_custody::scoped_leaf;
    use super::super::filegate_lock_probe::{PinnedProbeRoot, LOCK_NAME};
    use crate::app_core::{Core, CoreEvent};
    use crate::history::Source;
    use crate::history::service::HistoryFault;
    use crate::sync::guarded_note_write::{
        save_existing_note_under_custody, GuardedNoteWriteError,
    };
    use std::{fs, path::PathBuf, sync::Arc};

    struct Fixture {
        _dir: tempfile::TempDir,
        core: Arc<Core>,
        root: PathBuf,
        appdata: PathBuf,
        scope: PathBuf,
        profile: S3ConnectionProfile,
        keyspace: S3Keyspace,
        operation: OperationId,
        old_hash: String,
    }

    impl Fixture {
        fn admission(&self) -> RegisteredReadAdmission<'_> {
            RegisteredReadAdmission::open(&self.core, &self.root).unwrap()
        }

        fn open_stores(&self) -> (
            RegisteredReadAdmission<'_>,
            SqliteRegisteredS3Bindings,
            SqliteCustodyIdentityStore,
            SqliteSyncJournal,
        ) {
            let admission = self.admission();
            let bindings = SqliteRegisteredS3Bindings::open(
                &admission, &self.appdata.join("profile.sqlite"),
            ).unwrap();
            let custody = SqliteCustodyIdentityStore::open(
                &admission, &self.appdata.join("custody.sqlite"),
            ).unwrap();
            let journal = SqliteSyncJournal::open(
                &self.appdata.join("operation.sqlite"),
            ).unwrap();
            (admission, bindings, custody, journal)
        }
    }

    fn fixture() -> Fixture {
        fixture_with_previous_path("notes/source.md")
    }

    fn fixture_with_previous_path(previous_path: &str) -> Fixture {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("vault");
        let appdata = dir.path().join("appdata");
        fs::create_dir_all(root.join("notes")).unwrap();
        fs::create_dir_all(&appdata).unwrap();
        fs::write(root.join("notes/source.md"), b"unchanged original").unwrap();
        let core = Core::open(&appdata, Arc::new(|_: CoreEvent| {}));
        core.ui_state.resolve_workspace(root.to_str().unwrap(), 1).unwrap();

        let keyspace = S3Keyspace::new("akula/s3-protected-test", VaultId::new()).unwrap();
        let profile = S3ConnectionProfile {
            bucket: "akula-preimage-test".into(),
            region: "us-east-1".into(),
            endpoint: Some("http://127.0.0.1:9000".into()),
            force_path_style: true,
        };
        let manifest = S3ManifestV1::new(
            &keyspace, OperationId::new(), 1, None, vec![],
        ).unwrap();
        let head = S3VerifiedHead {
            pointer: S3HeadPointerV1::new(
                &keyspace, 1, manifest.manifest_id,
                &manifest.digest(&keyspace).unwrap(), None,
            ).unwrap(),
            etag: "\"pinned-head\"".into(),
            manifest,
        };
        let scope = dir.path().join("external-lock")
            .join(scoped_leaf(PinnedProbeRoot::open(&root).unwrap().identity()));
        fs::create_dir_all(&scope).unwrap();
        let lock = scope.join(LOCK_NAME);
        fs::write(&lock, b"existing OS lock").unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(&scope, fs::Permissions::from_mode(0o700)).unwrap();
            fs::set_permissions(&lock, fs::Permissions::from_mode(0o600)).unwrap();
        }
        #[cfg(unix)]
        let scope = fs::canonicalize(scope).unwrap();

        let admission = RegisteredReadAdmission::open(&core, &root).unwrap();
        let mut bindings = SqliteRegisteredS3Bindings::open(
            &admission, &appdata.join("profile.sqlite"),
        ).unwrap();
        bindings.bind_existing_verified_s3(
            &admission, "my-s3-profile", &profile, &keyspace, &head,
        ).unwrap();
        let mut custody = SqliteCustodyIdentityStore::open(
            &admission, &appdata.join("custody.sqlite"),
        ).unwrap();
        custody.bind_registered_s3(&admission, &bindings, &scope).unwrap();

        let mut journal = SqliteSyncJournal::open(
            &appdata.join("operation.sqlite"),
        ).unwrap();
        let old_hash = blake3::hash(b"unchanged original").to_hex().to_string();
        let document = DocumentId::new();
        let old_revision = RevisionId::new();
        let original = OperationIntent {
            operation_id: OperationId::new(),
            vault_id: keyspace.vault_id(),
            document_id: document,
            profile_id: "my-s3-profile".into(),
            revision_id: old_revision,
            action: JournalAction::UploadImmutable,
            path: SyncRelativePath::parse(previous_path).unwrap(),
            remote_object_id: format!("objects/{old_revision}"),
            remote_guard: Some(RemoteGuard::Absent),
            expected_content_hash: old_hash.clone(),
            expected_baseline: None,
        };
        journal.begin(original.clone()).unwrap();
        journal.mark_staged(original.operation_id, b"unchanged original").unwrap();
        journal.mark_applied(original.operation_id).unwrap();
        journal.mark_verified(
            original.operation_id, b"unchanged original", "provider-1",
        ).unwrap();
        journal.commit(original.operation_id).unwrap();

        let next_bytes = b"new cloud content";
        let next_hash = blake3::hash(next_bytes).to_hex().to_string();
        let operation = OperationId::new();
        journal.begin(OperationIntent {
            operation_id: operation,
            vault_id: keyspace.vault_id(),
            document_id: document,
            profile_id: "my-s3-profile".into(),
            revision_id: RevisionId::new(),
            action: JournalAction::StageDownload,
            path: SyncRelativePath::parse("notes/source.md").unwrap(),
            remote_object_id: keyspace.immutable_blob_key(&next_hash).unwrap(),
            remote_guard: None,
            expected_content_hash: next_hash,
            expected_baseline: Some(old_revision),
        }).unwrap();
        journal.mark_staged(operation, next_bytes).unwrap();
        drop(admission);

        Fixture { _dir: dir, core, root, appdata, scope, profile, keyspace,
            operation, old_hash }
    }


    #[test]
    fn guarded_s3_replace_attempt_fences_same_baseline_without_file_write() {
        let f=fixture();
        let (admission, bindings, custody, mut journal) = f.open_stores();
        let mut cache=SqliteDagStore::open(
            &f.appdata.join("cache.sqlite"),
        ).unwrap();
        let new_bytes=b"new cloud content";
        cache.store_blob(new_bytes).unwrap();
        let mut copy=SqliteProtectionStore::open(
            &f.appdata.join("originals.sqlite"),
        ).unwrap();
        assert!(fence_registered_s3_replace_attempt_once(
            &admission,&bindings,&f.profile,&f.keyspace,
            &custody,&f.scope,&mut journal,&cache,&copy,
            f.operation,&f.old_hash,
        ).is_err());
        assert!(journal.read_existing_replace_attempt(f.operation)
            .unwrap().is_none());
        capture_registered_s3_update_preimage(
            &admission,&bindings,&f.profile,&f.keyspace,
            &custody,&f.scope,&journal,&mut copy,
            f.operation,&f.old_hash,
        ).unwrap();
        let old_baseline=journal.baseline(f.keyspace.vault_id(),
            journal.get(f.operation).unwrap().unwrap().intent.document_id,
        ).unwrap();
        let recorded=fence_registered_s3_replace_attempt_once(
            &admission,&bindings,&f.profile,&f.keyspace,
            &custody,&f.scope,&mut journal,&cache,&copy,
            f.operation,&f.old_hash,
        ).unwrap();
        assert_eq!(recorded.preimage_hash,f.old_hash);
        assert!(matches!(fence_registered_s3_replace_attempt_once(
            &admission,&bindings,&f.profile,&f.keyspace,
            &custody,&f.scope,&mut journal,&cache,&copy,
            f.operation,&f.old_hash,
        ),Err(S3ProtectedPreimageError::Journal(
            JournalError::ExistingReplaceAttemptAlreadyRecorded
        ))));
        assert_eq!(fs::read(f.root.join("notes/source.md")).unwrap(),
            b"unchanged original");
        assert_eq!(journal.baseline(f.keyspace.vault_id(),
            journal.get(f.operation).unwrap().unwrap().intent.document_id,
        ).unwrap(),old_baseline);
        assert!(matches!(journal.mark_applied(f.operation),
            Err(JournalError::LocalDownloadNeedsNativeReceipt)));
        drop(journal);
        let recovered=SqliteSyncJournal::open(
            &f.appdata.join("operation.sqlite"),
        ).unwrap();
        assert_eq!(recovered.read_existing_replace_attempt(f.operation)
            .unwrap(),Some(recorded));
    }

    #[test]
    fn guarded_replace_attempt_holds_after_local_inode_replacement() {
        let f=fixture();
        let (admission, bindings, custody, mut journal) = f.open_stores();
        let mut cache=SqliteDagStore::open(
            &f.appdata.join("cache.sqlite"),
        ).unwrap();
        cache.store_blob(b"new cloud content").unwrap();
        let mut copy=SqliteProtectionStore::open(
            &f.appdata.join("originals.sqlite"),
        ).unwrap();
        capture_registered_s3_update_preimage(
            &admission,&bindings,&f.profile,&f.keyspace,
            &custody,&f.scope,&journal,&mut copy,
            f.operation,&f.old_hash,
        ).unwrap();
        let path=f.root.join("notes/source.md");
        fs::rename(&path,f.root.join("notes/previous.md")).unwrap();
        fs::write(&path,b"unchanged original").unwrap();
        assert!(fence_registered_s3_replace_attempt_once(
            &admission,&bindings,&f.profile,&f.keyspace,
            &custody,&f.scope,&mut journal,&cache,&copy,
            f.operation,&f.old_hash,
        ).is_err());
        assert!(journal.read_existing_replace_attempt(f.operation)
            .unwrap().is_none());
        assert_eq!(fs::read(&path).unwrap(),b"unchanged original");
    }

    // This exercises REAL Core File Gate + HistoryService against disposable
    // temporary files, after the V7 once-only S3 replace fence. It does not
    // wire an automatic S3 writer or mint a native durability receipt.
    #[test]
    fn fenced_s3_update_can_use_real_guarded_filegate_but_not_promote_baseline() {
        let f = fixture();
        let (admission, bindings, custody, mut journal) = f.open_stores();
        let mut cache = SqliteDagStore::open(
            &f.appdata.join("cache.sqlite"),
        ).unwrap();
        let new_bytes = b"new cloud content";
        cache.store_blob(new_bytes).unwrap();
        let mut copies = SqliteProtectionStore::open(
            &f.appdata.join("originals.sqlite"),
        ).unwrap();
        capture_registered_s3_update_preimage(
            &admission, &bindings, &f.profile, &f.keyspace,
            &custody, &f.scope, &journal, &mut copies,
            f.operation, &f.old_hash,
        ).unwrap();
        let operation = journal.get(f.operation).unwrap().unwrap();
        let baseline = journal.baseline(
            operation.intent.vault_id, operation.intent.document_id,
        ).unwrap();
        let claimed = fence_registered_s3_replace_attempt_once(
            &admission, &bindings, &f.profile, &f.keyspace,
            &custody, &f.scope, &mut journal, &cache, &copies,
            f.operation, &f.old_hash,
        ).unwrap();

        // Existing experimental Core writer is the ONLY primary writer.
        // The durable claim by itself remains a diagnostic, not permission.
        let result = save_existing_note_under_custody(
            &admission, &custody, f.keyspace.vault_id(), &f.scope,
            &operation.intent.path, std::str::from_utf8(new_bytes).unwrap(),
            &f.old_hash, Source::External, Some("unconfirmed-s3-update"),
        );
        assert!(result.is_ok(), "existing guarded File Gate failed: {result:?}");
        let target = f.root.join(operation.intent.path.as_str());
        assert_eq!(fs::read(&target).unwrap(), new_bytes);
        assert!(f.core.history.page(
            &|| vec![f.root.clone()], &target, 0, 8,
        ).total > 0, "the real HistoryService must observe the File Gate save");
        assert_eq!(journal.baseline(
            operation.intent.vault_id, operation.intent.document_id,
        ).unwrap(), baseline, "File Gate success cannot promote remote baseline");
        assert_eq!(journal.get(f.operation).unwrap().unwrap().phase,
            JournalPhase::Staged);
        assert!(matches!(journal.mark_applied(f.operation),
            Err(JournalError::LocalDownloadNeedsNativeReceipt)));
        let original = copies.read_bound_preimage(f.operation).unwrap().unwrap();
        assert_eq!(original.original.bytes, b"unchanged original");
        assert_eq!(journal.read_existing_replace_attempt(f.operation)
            .unwrap(), Some(claimed.clone()));
        // A fresh journal instance cannot grant another attempt, even after
        // the first File Gate save made the desired new bytes visible.
        drop(journal);
        let mut reopened = SqliteSyncJournal::open(
            &f.appdata.join("operation.sqlite"),
        ).unwrap();
        assert!(matches!(reopened.record_existing_replace_attempt_once(
            &operation.intent, &original,
        ), Err(JournalError::ExistingReplaceAttemptAlreadyRecorded)));
        assert_eq!(reopened.read_existing_replace_attempt(f.operation)
            .unwrap(), Some(claimed));
    }

    #[test]
    fn fenced_s3_filegate_history_failure_is_uncertain_and_original_survives() {
        let f = fixture();
        let (admission, bindings, custody, mut journal) = f.open_stores();
        let mut cache = SqliteDagStore::open(
            &f.appdata.join("cache.sqlite"),
        ).unwrap();
        cache.store_blob(b"new cloud content").unwrap();
        let mut copies = SqliteProtectionStore::open(
            &f.appdata.join("originals.sqlite"),
        ).unwrap();
        capture_registered_s3_update_preimage(
            &admission, &bindings, &f.profile, &f.keyspace,
            &custody, &f.scope, &journal, &mut copies,
            f.operation, &f.old_hash,
        ).unwrap();
        let intent = journal.get(f.operation).unwrap().unwrap().intent;
        let baseline = journal.baseline(
            intent.vault_id, intent.document_id,
        ).unwrap();
        let claimed = fence_registered_s3_replace_attempt_once(
            &admission, &bindings, &f.profile, &f.keyspace,
            &custody, &f.scope, &mut journal, &cache, &copies,
            f.operation, &f.old_hash,
        ).unwrap();

        f.core.history.fail_once(HistoryFault::CreateVersion);
        let failed = save_existing_note_under_custody(
            &admission, &custody, f.keyspace.vault_id(), &f.scope,
            &intent.path, "new cloud content", &f.old_hash,
            Source::External, Some("ambiguous-s3-update"),
        );
        assert!(matches!(failed, Err(GuardedNoteWriteError::NeedsReview(_))),
            "a failed HistoryService is NOT a successful remote ACK: {failed:?}");
        assert_eq!(fs::read(f.root.join(intent.path.as_str())).unwrap(),
            b"new cloud content",
            "a primary write may be visible despite an error in history");
        assert_eq!(copies.read_bound_preimage(f.operation)
            .unwrap().unwrap().original.bytes, b"unchanged original");
        assert_eq!(journal.get(f.operation).unwrap().unwrap().phase,
            JournalPhase::Staged);
        assert_eq!(journal.baseline(
            intent.vault_id, intent.document_id,
        ).unwrap(), baseline);
        assert_eq!(journal.read_existing_replace_attempt(f.operation)
            .unwrap(), Some(claimed));
        assert!(matches!(journal.mark_applied(f.operation),
            Err(JournalError::LocalDownloadNeedsNativeReceipt)));
        let second = save_existing_note_under_custody(
            &admission, &custody, f.keyspace.vault_id(), &f.scope,
            &intent.path, "new cloud content", &f.old_hash,
            Source::External, None,
        );
        assert!(matches!(second, Err(GuardedNoteWriteError::NeedsReview(_))),
            "even a CAS failure inside entered File Gate is uncertain, never a retry grant");
        assert_eq!(fs::read(f.root.join(intent.path.as_str())).unwrap(),
            b"new cloud content", "a failed second CAS must preserve the visible first write");
    }

    #[test]
    fn s3_protected_preimage_is_durable_read_only_and_idempotent() {
        let f = fixture();
        let (admission, bindings, custody, mut journal) = f.open_stores();
        let copy_db = f.appdata.join("originals.sqlite");
        {
            let mut copy = SqliteProtectionStore::open(&copy_db).unwrap();
            assert_eq!(capture_registered_s3_update_preimage(
                &admission, &bindings, &f.profile, &f.keyspace,
                &custody, &f.scope, &journal, &mut copy,
                f.operation, &f.old_hash,
            ).unwrap(), ProtectionOutcome::Stored);
            assert_eq!(capture_registered_s3_update_preimage(
                &admission, &bindings, &f.profile, &f.keyspace,
                &custody, &f.scope, &journal, &mut copy,
                f.operation, &f.old_hash,
            ).unwrap(), ProtectionOutcome::AlreadyStored);
        }
        let copy = SqliteProtectionStore::open(&copy_db).unwrap();
        let saved = copy.read_bound_preimage(f.operation).unwrap().unwrap();
        assert_eq!(saved.original.bytes, b"unchanged original");
        assert_eq!(saved.original.content_hash, f.old_hash);
        assert_eq!(fs::read(f.root.join("notes/source.md")).unwrap(),
            b"unchanged original");
        assert_eq!(journal.get(f.operation).unwrap().unwrap().phase,
            JournalPhase::Staged);
        assert!(matches!(
            journal.mark_applied(f.operation),
            Err(JournalError::LocalDownloadNeedsNativeReceipt)
        ));
    }

    #[test]
    fn refuses_a_baseline_from_another_path_even_with_identical_bytes() {
        let f = fixture_with_previous_path("notes/some-other.md");
        let (admission, bindings, custody, journal) = f.open_stores();
        let mut copy = SqliteProtectionStore::open(
            &f.appdata.join("originals.sqlite"),
        ).unwrap();
        assert!(matches!(capture_registered_s3_update_preimage(
            &admission, &bindings, &f.profile, &f.keyspace,
            &custody, &f.scope, &journal, &mut copy,
            f.operation, &f.old_hash,
        ), Err(S3ProtectedPreimageError::PreviousBaselineChanged)));
        assert!(copy.read_bound_preimage(f.operation).unwrap().is_none());
        assert_eq!(fs::read(f.root.join("notes/source.md")).unwrap(),
            b"unchanged original");
    }

    #[test]
    fn s3_protected_preimage_refuses_pending_dirty_and_mismatched_local() {
        let f = fixture();
        let (admission, bindings, custody, journal) = f.open_stores();
        let mut copy = SqliteProtectionStore::open(
            &f.appdata.join("originals.sqlite"),
        ).unwrap();
        assert!(matches!(capture_registered_s3_update_preimage(
            &admission, &bindings, &f.profile, &f.keyspace,
            &custody, &f.scope, &journal, &mut copy,
            OperationId::new(), &f.old_hash,
        ), Err(S3ProtectedPreimageError::InvalidStagedUpdate)));

        let wrong = S3ConnectionProfile { region: "eu-west-1".into(),
            ..f.profile.clone() };
        assert!(matches!(capture_registered_s3_update_preimage(
            &admission, &bindings, &wrong, &f.keyspace,
            &custody, &f.scope, &journal, &mut copy,
            f.operation, &f.old_hash,
        ), Err(S3ProtectedPreimageError::InvalidRegisteredProfile)));

        let path = f.root.join("notes/source.md");
        f.core.documents.open(&f.core, &path, 0).unwrap();
        assert!(capture_registered_s3_update_preimage(
            &admission, &bindings, &f.profile, &f.keyspace,
            &custody, &f.scope, &journal, &mut copy,
            f.operation, &f.old_hash,
        ).is_err());
        f.core.documents.release(&f.core, &path);
        assert!(copy.read_bound_preimage(f.operation).unwrap().is_none());

        fs::write(&path, b"external concurrent edit").unwrap();
        assert!(matches!(capture_registered_s3_update_preimage(
            &admission, &bindings, &f.profile, &f.keyspace,
            &custody, &f.scope, &journal, &mut copy,
            f.operation, &f.old_hash,
        ), Err(S3ProtectedPreimageError::Capture(
            BoundCaptureError::OriginalHashMismatch
        ))));
        assert!(copy.read_bound_preimage(f.operation).unwrap().is_none());
    }

    #[test]
    fn s3_protected_preimage_refuses_replaced_custody_lock() {
        let f = fixture();
        let (admission, bindings, custody, journal) = f.open_stores();
        let mut copy = SqliteProtectionStore::open(
            &f.appdata.join("originals.sqlite"),
        ).unwrap();
        fs::rename(f.scope.join(LOCK_NAME), f.scope.join("old-lock")).unwrap();
        fs::write(f.scope.join(LOCK_NAME), b"replacement lock").unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(f.scope.join(LOCK_NAME),
                fs::Permissions::from_mode(0o600)).unwrap();
        }
        assert!(capture_registered_s3_update_preimage(
            &admission, &bindings, &f.profile, &f.keyspace,
            &custody, &f.scope, &journal, &mut copy,
            f.operation, &f.old_hash,
        ).is_err());
        assert!(copy.read_bound_preimage(f.operation).unwrap().is_none());
        assert_eq!(fs::read(f.root.join("notes/source.md")).unwrap(),
            b"unchanged original");
    }
