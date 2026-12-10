    use super::*;
    use crate::sync::{DocumentId, SyncRelativePath, VaultId};
    use super::super::snapshot_store::S3VerifiedRevisionMetadataStore;

    fn fixture(
        doc: DocumentId,
        id: RevisionId,
        parents: Vec<RevisionId>,
        data: &[u8],
    ) -> (S3RevisionRefV1, Vec<u8>) {
        let record = RevisionRecord {
            id, document_id: doc, parents,
            operation: RevisionOperation::Content {
                path: SyncRelativePath::parse("notes/fixture.md").unwrap(),
                blob_hash: blake3::hash(data).to_hex().to_string(),
            },
        };
        let raw = serde_json::to_vec(&record).unwrap();
        (S3RevisionRefV1 {
            revision_id: id,
            document_id: doc,
            revision_blake3: blake3::hash(&raw).to_hex().to_string(),
            blob_bytes: Some(data.len() as u64),
        }, raw)
    }

    fn cached(refs: Vec<(S3RevisionRefV1, Vec<u8>)>) -> S3VerifiedRevisionMetadataStore {
        let mut store = S3VerifiedRevisionMetadataStore::new(
            VaultId::new(), "pinned-prior-root".into(), 2*1024*1024,
        ).unwrap();
        for (r, b) in refs { store.accept(r,b).unwrap(); }
        store.validate_complete_dag().unwrap();
        store
    }

    #[test]
    fn cache_reuses_identical_immutable_revision_only() {
        let doc = DocumentId::new();
        let id = RevisionId::new();
        let first = fixture(doc, id, vec![], b"old-content");
        let mut store = cached(vec![first.clone()]);
        assert_eq!(cached_or_new(&store, &first.0).unwrap(), Some(first.1.clone()));
        let rewritten = fixture(doc, id, vec![], b"malicious-rewrite");
        assert!(matches!(
            cached_or_new(&store, &rewritten.0),
            Err(S3SelectiveReadError::ImmutableRevisionRewritten)
        ));
        assert_eq!(old_blobs(&store).unwrap().len(), 1);
        let tombstone = RevisionRecord {
            id: RevisionId::new(),
            document_id: doc,
            parents: vec![id],
            operation: RevisionOperation::Tombstone {
                path: SyncRelativePath::parse("notes/fixture.md").unwrap(),
            },
        };
        let raw = serde_json::to_vec(&tombstone).unwrap();
        let tref = S3RevisionRefV1 {
            revision_id: tombstone.id, document_id: doc,
            revision_blake3: blake3::hash(&raw).to_hex().to_string(),
            blob_bytes: None,
        };
        assert!(expected_blob(&tref, &raw).unwrap().is_none());
        store.accept(tref,raw).unwrap_err(); // Complete cache cannot be mutated.
    }

    #[test]
    fn previous_complete_cache_preserves_two_conflicting_offline_heads() {
        let doc = DocumentId::new();
        let base = RevisionId::new();
        let left = RevisionId::new();
        let right = RevisionId::new();
        let old = cached(vec![
            fixture(doc, base, vec![], b"base"),
            fixture(doc, left, vec![base], b"laptop-a"),
            fixture(doc, right, vec![base], b"laptop-b"),
        ]);
        assert_eq!(old.len(), 3);
        for id in [base,left,right] {
            assert!(old.cached_revision(id).is_some());
        }
        assert!(old.is_verified_for(old.verified_revision_inventory().unwrap().vault_id, "pinned-prior-root"));
    }

    #[test]
    fn blob_lengths_and_tombstones_are_checked_without_writes() {
        let doc = DocumentId::new();
        let id = RevisionId::new();
        let (mut r, bytes) = fixture(doc, id, vec![], b"abc");
        assert_eq!(expected_blob(&r, &bytes).unwrap().unwrap().1, 3);
        r.blob_bytes = None;
        assert!(matches!(
            expected_blob(&r, &bytes),
            Err(S3SelectiveReadError::Head(S3HeadError::InvalidRevision))
        ));
    }

    /// End-to-end AWS SDK + disposable MinIO. Exercises the actual
    /// canonical full pinning of genesis, durable SQLite anchor, then
    /// *selective* verification of one newly published revision/blob.
    /// Never touches real buckets or user vaults.
    #[tokio::test]
    #[ignore = "requires isolated localhost MinIO and CI-only credentials"]
    async fn live_minio_selective_one_edit_reuses_unchanged_revision_and_blob() {
        use crate::sync::{
            OperationId, S3ConnectionProfile, S3Keyspace, S3PutCondition,
            S3ManifestShardV1, S3RemoteAnchorScope, S3RemoteAnchorJournal,
            S3HeadPointerV1, S3ManifestDeltaLimits,
        };
        use tempfile::tempdir;

        let endpoint = std::env::var("AQ_S3_TEST_ENDPOINT")
            .expect("isolated localhost MinIO required");
        assert!(
            endpoint.starts_with("http://127.0.0.1:")
                || endpoint.starts_with("http://localhost:"),
        );
        let bucket = format!("akula-selective-{}", uuid::Uuid::new_v4().simple());
        let shared = aws_config::defaults(aws_config::BehaviorVersion::latest())
            .region(aws_config::Region::new("us-east-1"))
            .load()
            .await;
        let sdk = aws_sdk_s3::Client::from_conf(
            aws_sdk_s3::config::Builder::from(&shared)
                .endpoint_url(endpoint.clone()).force_path_style(true).build(),
        );
        sdk.create_bucket().bucket(bucket.clone()).send().await.unwrap();
        let profile = S3ConnectionProfile {
            bucket, region: "us-east-1".into(),
            endpoint: Some(endpoint), force_path_style: true,
        };
        let ns = S3Keyspace::new("akula/selective", VaultId::new()).unwrap();
        let client = AwsS3ProbeClient::connect(profile.clone(), ns.clone())
            .await.unwrap();
        let scope = S3RemoteAnchorScope::new(
            "selective-ci", "verified-disposable-ci-minio",
            &profile, &ns,
        ).unwrap();

        let (old_ref, old_json) = fixture(
            DocumentId::new(), RevisionId::new(), vec![], b"old-blob",
        );
        let old_blob = b"old-blob";
        let old_record: RevisionRecord = serde_json::from_slice(&old_json).unwrap();
        let old_hash = match old_record.operation {
            RevisionOperation::Content { blob_hash, .. } => blob_hash,
            _ => unreachable!(),
        };
        let old_shard = S3ManifestShardV1::new(
            &ns, OperationId::new(), vec![old_ref.clone()],
        ).unwrap();
        let old_shard_bytes = old_shard.encode(&ns).unwrap();
        let old_shard_ref = old_shard.reference(&ns).unwrap();
        let old_manifest = S3ManifestV1::new(
            &ns, OperationId::new(), 1, None, vec![old_shard_ref.clone()],
        ).unwrap();
        let old_manifest_bytes = old_manifest.encode(&ns).unwrap();
        let old_head = S3HeadPointerV1::new(
            &ns, 1, old_manifest.manifest_id,
            &blake3::hash(&old_manifest_bytes).to_hex().to_string(), None,
        ).unwrap();

        for (key, bytes) in [
            (ns.immutable_blob_key(&old_hash).unwrap(), old_blob.to_vec()),
            (ns.immutable_revision_key(old_ref.revision_id), old_json.clone()),
            (ns.immutable_manifest_key(old_shard.shard_id), old_shard_bytes),
            (ns.immutable_manifest_key(old_manifest.manifest_id), old_manifest_bytes.clone()),
        ] {
            client.put_conditionally(&key, &bytes, S3PutCondition::IfAbsent)
                .await.unwrap();
        }
        let first_write = client.put_conditionally(
            &ns.current_head_key(), &old_head.encode(&ns).unwrap(),
            S3PutCondition::IfAbsent,
        ).await.unwrap();

        let old_cache = client.materialize_verified_revision_metadata_store(512*1024)
            .await.unwrap().unwrap();
        let verified_head = client.read_verified_head().await.unwrap().unwrap();
        let pinned = client.pin_revision_snapshot().await.unwrap().unwrap();
        let dir = tempdir().unwrap();
        let path = dir.path().join("selective-anchor.sqlite");
        let mut journal = S3RemoteAnchorJournal::open(&path).unwrap();
        journal.record_verified_remote(
            &scope, &verified_head, &pinned, &[old_manifest_bytes],
        ).unwrap();
        drop(journal);
        let journal = S3RemoteAnchorJournal::open(&path).unwrap();
        // Cache was generated by canonical FULL pinning and is persisted
        // separately from the remote anchor in private app-data SQLite.
        let hints_path = dir.path().join("verified-metadata-hints.sqlite");
        let mut hints = crate::sync::S3VerifiedHintsJournal::open(&hints_path).unwrap();
        hints.persist_after_full_pin(&scope, &journal, &old_cache).unwrap();
        drop(hints);
        let hints = crate::sync::S3VerifiedHintsJournal::open(&hints_path).unwrap();

        let new_data = b"brand-new-blob";
        let (new_ref, new_json) = fixture(
            DocumentId::new(), RevisionId::new(), vec![], new_data,
        );
        let new_record: RevisionRecord = serde_json::from_slice(&new_json).unwrap();
        let new_hash = match new_record.operation {
            RevisionOperation::Content { blob_hash, .. } => blob_hash,
            _ => unreachable!(),
        };
        let new_shard = S3ManifestShardV1::new(
            &ns, OperationId::new(), vec![new_ref.clone()],
        ).unwrap();
        let new_shard_bytes = new_shard.encode(&ns).unwrap();
        let mut shard_refs = vec![old_shard_ref, new_shard.reference(&ns).unwrap()];
        shard_refs.sort_by_key(|shard|shard.first_revision);
        let new_manifest = S3ManifestV1::new(
            &ns, OperationId::new(), 2,
            Some((old_manifest.manifest_id, old_head.manifest_blake3().to_owned())),
            shard_refs,
        ).unwrap();
        let new_manifest_bytes = new_manifest.encode(&ns).unwrap();
        let new_head = S3HeadPointerV1::new(
            &ns, 2, new_manifest.manifest_id,
            &blake3::hash(&new_manifest_bytes).to_hex().to_string(),
            Some(old_manifest.manifest_id),
        ).unwrap();

        for (key, bytes) in [
            (ns.immutable_revision_key(new_ref.revision_id), new_json),
            (ns.immutable_manifest_key(new_shard.shard_id), new_shard_bytes),
            (ns.immutable_manifest_key(new_manifest.manifest_id), new_manifest_bytes),
        ] {
            client.put_conditionally(&key, &bytes, S3PutCondition::IfAbsent)
                .await.unwrap();
        }
        let second_write = client.put_conditionally(
            &ns.current_head_key(), &new_head.encode(&ns).unwrap(),
            S3PutCondition::IfMatch(first_write.etag),
        ).await.unwrap();

        // Even correctly linked manifest/revision JSON cannot claim a valid
        // candidate until its *new* content blob was fetched and hashed.
        assert!(matches!(
            client.inspect_selective_s3_revision_changes(
                &scope, &journal, &old_cache, 512*1024,
                S3ManifestDeltaLimits::default(),
            ).await,
            Err(S3SelectiveReadError::Transport(S3TransportError::NotFound)),
        ));
        client.put_conditionally(
            &ns.immutable_blob_key(&new_hash).unwrap(),
            new_data, S3PutCondition::IfAbsent,
        ).await.unwrap();

        // Simulate the application cold-restarting: discard the in-memory
        // verified metadata and recover only via private SQLite hint rows.
        drop(old_cache);
        let before = client.test_io_snapshot();
        let inspected = client.inspect_selective_from_persisted_hints(
            &scope, &journal, &hints,
            S3ManifestDeltaLimits::default(),
        ).await.unwrap();
        let after = client.test_io_snapshot().since(before);
        assert!(after.get > 0);
        assert!(after.get < 20, "must not freshly re-download all old blob versions");
        assert_eq!(inspected.total_revisions, 2);
        assert_eq!(inspected.reused_shards, 1);
        assert_eq!(inspected.checked_new_shards, 1);
        assert_eq!(inspected.reused_revision_json, 1);
        assert_eq!(inspected.downloaded_revision_json, 1);
        assert_eq!(inspected.newly_verified_blobs, 1);
        assert_eq!(inspected.new_revision_ids, vec![new_ref.revision_id]);
        assert!(inspected.requires_full_apply_gate);

        // Preview is read-only: prior durable observation remains unchanged.
        assert_eq!(journal.load(&scope).unwrap().unwrap().pointer(), &old_head);

        // One more offline generation preserves both earlier revisions and
        // adds a tombstone. Only latest + old snapshots would be inadequate:
        // a subsequent overwrite could otherwise hide the tombstone entirely.
        let tombstone_id = RevisionId::new();
        let tombstone = RevisionRecord {
            id: tombstone_id,
            document_id: new_ref.document_id,
            parents: vec![new_ref.revision_id],
            operation: RevisionOperation::Tombstone {
                path: SyncRelativePath::parse("notes/fixture.md").unwrap(),
            },
        };
        let tomb_json = serde_json::to_vec(&tombstone).unwrap();
        let tomb_ref = S3RevisionRefV1 {
            revision_id: tombstone_id, document_id: new_ref.document_id,
            revision_blake3: blake3::hash(&tomb_json).to_hex().to_string(),
            blob_bytes: None,
        };
        let tomb_shard = S3ManifestShardV1::new(
            &ns, OperationId::new(), vec![tomb_ref.clone()],
        ).unwrap();
        let mut third_refs = vec![
            old_shard.reference(&ns).unwrap(),
            new_shard.reference(&ns).unwrap(),
            tomb_shard.reference(&ns).unwrap(),
        ];
        third_refs.sort_by_key(|r| r.first_revision);
        let third = S3ManifestV1::new(
            &ns, OperationId::new(), 3,
            Some((new_manifest.manifest_id, new_head.manifest_blake3().to_owned())),
            third_refs,
        ).unwrap();
        let third_json = third.encode(&ns).unwrap();
        let third_head = S3HeadPointerV1::new(
            &ns, 3, third.manifest_id,
            &blake3::hash(&third_json).to_hex().to_string(),
            Some(new_manifest.manifest_id),
        ).unwrap();
        for (key, bytes) in [
            (ns.immutable_revision_key(tombstone_id), tomb_json),
            (ns.immutable_manifest_key(tomb_shard.shard_id), tomb_shard.encode(&ns).unwrap()),
            (ns.immutable_manifest_key(third.manifest_id), third_json),
        ] {
            client.put_conditionally(&key, &bytes, S3PutCondition::IfAbsent)
                .await.unwrap();
        }
        let third_write = client.put_conditionally(
            &ns.current_head_key(), &third_head.encode(&ns).unwrap(),
            S3PutCondition::IfMatch(second_write.etag),
        ).await.unwrap();
        let after_two_offline_generations = client.inspect_selective_from_persisted_hints(
            &scope, &journal, &hints,
            S3ManifestDeltaLimits::default(),
        ).await.unwrap();
        assert_eq!(after_two_offline_generations.total_revisions, 3);
        assert_eq!(after_two_offline_generations.reused_revision_json, 1);
        assert_eq!(after_two_offline_generations.downloaded_revision_json, 2);
        assert_eq!(after_two_offline_generations.newly_verified_blobs, 1);
        assert_eq!(after_two_offline_generations.new_revision_ids.len(), 2);
        assert!(after_two_offline_generations.new_revision_ids.contains(&tombstone_id));

        // Malicious/nonappend publisher drops the tombstone in a *fourth*
        // generation. Even though the newest root has a valid hash and DAG,
        // full per-generation history verification rejects its disappearance.
        let mut dropped_refs = vec![
            old_shard.reference(&ns).unwrap(),
            new_shard.reference(&ns).unwrap(),
        ];
        dropped_refs.sort_by_key(|r| r.first_revision);
        let dropped = S3ManifestV1::new(
            &ns, OperationId::new(), 4,
            Some((third.manifest_id, third_head.manifest_blake3().to_owned())),
            dropped_refs,
        ).unwrap();
        client.put_conditionally(
            &ns.immutable_manifest_key(dropped.manifest_id),
            &dropped.encode(&ns).unwrap(),
            S3PutCondition::IfAbsent,
        ).await.unwrap();
        let dropped_head = S3HeadPointerV1::new(
            &ns, 4, dropped.manifest_id, &dropped.digest(&ns).unwrap(),
            Some(third.manifest_id),
        ).unwrap();
        client.put_conditionally(
            &ns.current_head_key(), &dropped_head.encode(&ns).unwrap(),
            S3PutCondition::IfMatch(third_write.etag),
        ).await.unwrap();
        assert!(matches!(
            client.inspect_selective_from_persisted_hints(
                &scope, &journal, &hints, S3ManifestDeltaLimits::default(),
            ).await,
            Err(super::super::verified_cache_disk::S3VerifiedHintsError::Selective(
                S3SelectiveReadError::MissingPreviouslyVerifiedRevision
            ))
        ));
        assert_eq!(journal.load(&scope).unwrap().unwrap().pointer(), &old_head);
    }
