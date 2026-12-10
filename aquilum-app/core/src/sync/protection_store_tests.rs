    use super::*;
    use std::fs;

    fn path(raw: &str) -> SyncRelativePath {
        SyncRelativePath::parse(raw).unwrap()
    }

    #[test]
    fn protection_store_survives_reopen_without_touching_original_file() {
        let root = tempfile::tempdir().unwrap();
        let db = root.path().join("appdata").join("protection.sqlite3");
        fs::create_dir_all(db.parent().unwrap()).unwrap();
        let original = root.path().join("user-document.md");
        let bytes = "Глава 140 😀\n".as_bytes();
        fs::write(&original, bytes).unwrap();
        let id = OperationId::new();
        let digest = blake3::hash(bytes).to_hex().to_string();
        let p = path("notes/Глава 140.md");
        {
            let mut store = SqliteProtectionStore::open(&db).unwrap();
            assert_eq!(
                store.store_preimage(id, &p, &digest, bytes).unwrap(),
                ProtectionOutcome::Stored
            );
        }
        let store = SqliteProtectionStore::open(&db).unwrap();
        let restored = store.read_preimage(id).unwrap().unwrap();
        assert_eq!(restored.bytes, bytes);
        assert_eq!(restored.path, p);
        assert_eq!(restored.content_hash, digest);
        assert_eq!(fs::read(original).unwrap(), bytes);
    }

    #[test]
    fn same_operation_is_idempotent_and_never_replaces_an_original() {
        let temp = tempfile::tempdir().unwrap();
        let db = temp.path().join("protection.sqlite");
        let mut store = SqliteProtectionStore::open(&db).unwrap();
        let id = OperationId::new();
        let bytes = b"first original";
        let hash = blake3::hash(bytes).to_hex().to_string();
        let p = path("notes/a.md");
        assert_eq!(store.store_preimage(id, &p, &hash, bytes).unwrap(), ProtectionOutcome::Stored);
        assert_eq!(
            store.store_preimage(id, &p, &hash, bytes).unwrap(),
            ProtectionOutcome::AlreadyStored
        );
        assert!(matches!(
            store.store_preimage(id, &path("notes/b.md"), &hash, bytes),
            Err(ProtectionStoreError::OperationCollision)
        ));
        let modified = b"other original";
        let modified_hash = blake3::hash(modified).to_hex().to_string();
        assert!(matches!(
            store.store_preimage(id, &p, &modified_hash, modified),
            Err(ProtectionStoreError::OperationCollision)
        ));
        assert_eq!(store.read_preimage(id).unwrap().unwrap().bytes, bytes);
    }

    #[test]
    fn wrong_hash_and_unbounded_payload_refuse_before_persisting() {
        let temp = tempfile::tempdir().unwrap();
        let mut store = SqliteProtectionStore::open(&temp.path().join("p.sqlite")).unwrap();
        let id = OperationId::new();
        let p = path("notes/a.md");
        assert!(matches!(
            store.store_preimage(id, &p, "wrong", b"actual"),
            Err(ProtectionStoreError::WrongContentHash)
        ));
        let too_big = vec![0u8; MAX_PROTECTED_ORIGINAL_BYTES + 1];
        let hash = blake3::hash(&too_big).to_hex().to_string();
        assert!(matches!(
            store.store_preimage(id, &p, &hash, &too_big),
            Err(ProtectionStoreError::TooLarge)
        ));
        assert!(store.read_preimage(id).unwrap().is_none());
        let empty_hash = blake3::hash(b"").to_hex().to_string();
        assert_eq!(
            store.store_preimage(id, &p, &empty_hash, b"").unwrap(),
            ProtectionOutcome::Stored
        );
    }

    #[test]
    fn corruption_in_persisted_bytes_or_metadata_fails_closed() {
        let temp = tempfile::tempdir().unwrap();
        let mut store = SqliteProtectionStore::open(&temp.path().join("p.sqlite")).unwrap();
        let id = OperationId::new();
        let data = b"protected bytes";
        let hash = blake3::hash(data).to_hex().to_string();
        store.store_preimage(id, &path("notes/a.md"), &hash, data).unwrap();
        store.connection.execute(
            "UPDATE protected_originals SET original_bytes = ?1 WHERE operation_id = ?2",
            params![b"corrupted bytes".as_slice(), id.to_string()],
        ).unwrap();
        assert!(matches!(
            store.read_preimage(id),
            Err(ProtectionStoreError::CorruptedRecord)
        ));
        assert!(matches!(
            store.store_preimage(id, &path("notes/a.md"), &hash, data),
            Err(ProtectionStoreError::CorruptedRecord)
        ));
    }

    #[test]
    fn unknown_future_schema_fails_closed_without_migrating_it() {
        let temp = tempfile::tempdir().unwrap();
        let db = temp.path().join("p.sqlite");
        let store = SqliteProtectionStore::open(&db).unwrap();
        store.connection.pragma_update(None, "user_version", 3).unwrap();
        drop(store);
        assert!(matches!(
            SqliteProtectionStore::open(&db),
            Err(ProtectionStoreError::UnsupportedSchema(3))
        ));
    }

    fn opened_id(device: u64, file: u64) -> PinnedFileIdentity {
        PinnedFileIdentity { device, file }
    }

    #[test]
    fn bound_preimages_are_atomically_recorded_and_verified_after_reopen() {
        let temp = tempfile::tempdir().unwrap();
        let db = temp.path().join("p.sqlite");
        let id = OperationId::new();
        let p = path("notes/abc.md");
        let data = b"original\n";
        let hash = blake3::hash(data).to_hex().to_string();
        let root = opened_id(u64::MAX, 7);
        let file = opened_id(42, u64::MAX);
        {
            let mut store = SqliteProtectionStore::open(&db).unwrap();
            assert_eq!(
                store.store_bound_preimage(id, &p, &hash, data, root, file).unwrap(),
                ProtectionOutcome::Stored
            );
            assert_eq!(
                store.store_bound_preimage(id, &p, &hash, data, root, file).unwrap(),
                ProtectionOutcome::AlreadyStored
            );
            assert!(matches!(
                store.store_bound_preimage(id, &p, &hash, data, root, opened_id(42, 6)),
                Err(ProtectionStoreError::OperationCollision)
            ));
            assert!(matches!(
                store.store_bound_preimage(id, &p, &hash, data, opened_id(9, 9), file),
                Err(ProtectionStoreError::OperationCollision)
            ));
        }
        let store = SqliteProtectionStore::open(&db).unwrap();
        let original = store.read_bound_preimage(id).unwrap().unwrap();
        assert_eq!(original.original.bytes, data);
        assert_eq!(original.root, root);
        assert_eq!(original.file, file);
    }

    #[test]
    fn bound_preimages_refuse_legacy_promotions_and_migrate_v1_losslessly() {
        let temp = tempfile::tempdir().unwrap();
        let db = temp.path().join("legacy.sqlite");
        let id = OperationId::new();
        let p = path("notes/legacy.md");
        let bytes = b"legacy protected";
        let hash = blake3::hash(bytes).to_hex().to_string();
        {
            let connection = Connection::open(&db).unwrap();
            connection.execute_batch(
                "CREATE TABLE protected_originals (
                    operation_id TEXT PRIMARY KEY NOT NULL,
                    relative_path TEXT NOT NULL,
                    content_hash TEXT NOT NULL,
                    byte_length INTEGER NOT NULL,
                    original_bytes BLOB NOT NULL);
                 PRAGMA user_version = 1;",
            ).unwrap();
            connection.execute(
                "INSERT INTO protected_originals
                 (operation_id, relative_path, content_hash, byte_length, original_bytes)
                 VALUES (?1, ?2, ?3, ?4, ?5)",
                params![id.to_string(), p.as_str(), &hash, bytes.len() as i64, bytes],
            ).unwrap();
        }
        let mut store = SqliteProtectionStore::open(&db).unwrap();
        assert_eq!(
            store.connection.query_row("PRAGMA user_version", [], |row| row.get::<_, i64>(0)).unwrap(),
            2
        );
        assert_eq!(store.read_preimage(id).unwrap().unwrap().bytes, bytes);
        assert!(matches!(
            store.read_bound_preimage(id), Err(ProtectionStoreError::UnboundOriginal)
        ));
        assert!(matches!(
            store.store_bound_preimage(id, &p, &hash, bytes, opened_id(1, 2), opened_id(3, 4)),
            Err(ProtectionStoreError::OperationCollision)
        ));
        assert_eq!(store.read_preimage(id).unwrap().unwrap().bytes, bytes);
        let fresh = OperationId::new();
        assert_eq!(
            store.store_bound_preimage(fresh, &p, &hash, bytes, opened_id(1, 2), opened_id(3, 4)).unwrap(),
            ProtectionOutcome::Stored
        );
    }

    #[test]
    fn corrupt_bound_identity_is_never_trusted() {
        let temp = tempfile::tempdir().unwrap();
        let mut store = SqliteProtectionStore::open(&temp.path().join("p.sqlite")).unwrap();
        let id = OperationId::new();
        let bytes = b"original";
        let hash = blake3::hash(bytes).to_hex().to_string();
        store.store_bound_preimage(
            id, &path("notes/a.md"), &hash, bytes, opened_id(1, 2), opened_id(3, 4)
        ).unwrap();
        store.connection.execute(
            "UPDATE bound_preimages SET source_file = 'not-a-file-id' WHERE operation_id = ?1",
            [id.to_string()],
        ).unwrap();
        assert!(matches!(
            store.read_bound_preimage(id), Err(ProtectionStoreError::CorruptedRecord)
        ));
        assert!(matches!(
            store.store_bound_preimage(
                id, &path("notes/a.md"), &hash, bytes, opened_id(1, 2), opened_id(3, 4)
            ),
            Err(ProtectionStoreError::CorruptedRecord)
        ));

    }

    #[test]
    fn cold_open_existing_original_is_read_only_and_survives_reopen() {
        let tmp = tempfile::tempdir().unwrap();
        let database = tmp.path().join("cold.sqlite");
        let operation = OperationId::new();
        let original = b"original bytes for recovery";
        let hash = blake3::hash(original).to_hex().to_string();
        let root = opened_id(15, 17);
        let source = opened_id(15, 19);
        {
            let mut writer = SqliteProtectionStore::open(&database).unwrap();
            writer.store_bound_preimage(
                operation, &path("folder/a.md"), &hash, original, root, source,
            ).unwrap();
        }

        let cold = SqliteProtectionStore::open_existing_read_only(&database).unwrap();
        let kept = cold.read_bound_preimage(operation).unwrap().unwrap();
        assert_eq!(kept.original.bytes, original);
        assert_eq!(kept.original.content_hash, hash);
        assert_eq!(kept.root, root);
        assert_eq!(kept.file, source);
        assert!(cold.connection.execute(
            "DELETE FROM protected_originals WHERE operation_id = ?1",
            [operation.to_string()],
        ).is_err(), "a cold read must not delete protected original");
        let again = SqliteProtectionStore::open_existing_read_only(&database).unwrap();
        assert!(again.read_bound_preimage(operation).unwrap().is_some());
    }

    #[test]
    fn cold_open_missing_or_legacy_schema_must_not_create_or_migrate() {
        let tmp = tempfile::tempdir().unwrap();
        let missing = tmp.path().join("not-created.sqlite");
        assert!(SqliteProtectionStore::open_existing_read_only(&missing).is_err());
        assert!(!missing.exists(), "read-only recovery created an evidence file");

        let legacy = tmp.path().join("legacy-v1.sqlite");
        let connection = Connection::open(&legacy).unwrap();
        connection.execute_batch(
            "PRAGMA user_version = 1;
             CREATE TABLE protected_originals (
                 operation_id TEXT PRIMARY KEY NOT NULL,
                 relative_path TEXT NOT NULL,
                 content_hash TEXT NOT NULL,
                 byte_length INTEGER NOT NULL,
                 original_bytes BLOB NOT NULL
             );",
        ).unwrap();
        drop(connection);
        assert!(matches!(
            SqliteProtectionStore::open_existing_read_only(&legacy),
            Err(ProtectionStoreError::UnsupportedSchema(1))
        ));
        let connection = Connection::open(&legacy).unwrap();
        let version: i64 = connection.query_row(
            "PRAGMA user_version", [], |row| row.get(0),
        ).unwrap();
        assert_eq!(version, 1);
        let migrated: i64 = connection.query_row(
            "SELECT COUNT(*) FROM sqlite_master WHERE name='bound_preimages'",
            [], |row| row.get(0),
        ).unwrap();
        assert_eq!(migrated, 0);
    }
