    use super::*;
    use crate::sync::{
        collect_verified_listing, plan_revision_exchange, DeltaPlanError,
        DocumentId, RevisionId, SyncRelativePath,
    };

    fn fixture(
        document: DocumentId,
        parents: Vec<RevisionId>,
        content: &[u8],
    ) -> (S3RevisionRefV1, Vec<u8>) {
        let revision = RevisionRecord {
            id: RevisionId::new(),
            document_id: document,
            parents,
            operation: RevisionOperation::Content {
                path: SyncRelativePath::parse("notes/test.md").unwrap(),
                blob_hash: blake3::hash(content).to_hex().to_string(),
            },
        };
        let bytes = serde_json::to_vec(&revision).unwrap();
        (S3RevisionRefV1 {
            revision_id: revision.id,
            document_id: document,
            revision_blake3: blake3::hash(&bytes).to_hex().to_string(),
            blob_bytes: Some(content.len() as u64),
        }, bytes)
    }

    fn view_three() -> S3VerifiedRevisionMetadataStore {
        let document = DocumentId::new();
        let (root, a) = fixture(document, vec![], b"root");
        let (left, b) = fixture(document, vec![root.revision_id], b"alice");
        let (right, c) = fixture(document, vec![root.revision_id], b"bob");
        let mut store = S3VerifiedRevisionMetadataStore::new(
            VaultId::new(), "manifest-identity:verified-hash".into(), 1_048_576,
        ).unwrap();
        // Unordered arrivals are okay; closure is checked at the end.
        store.accept(left, b).unwrap();
        store.accept(right, c).unwrap();
        store.accept(root, a).unwrap();
        store.validate_complete_dag().unwrap();
        store
    }

    #[test]
    fn provider_collects_complete_pinned_pages_and_never_mutates() {
        let mut store = view_three();
        assert_eq!(store.len(), 3);
        assert!(store.total_bytes() > 0);
        let listing = collect_verified_listing(&store, 1, 3).unwrap();
        assert_eq!(listing.objects.len(), 3);
        assert_eq!(listing.snapshot_id, store.snapshot_id());
        assert!(listing.objects.iter().all(|o| o.id.starts_with("revisions/")
            && o.content_hash.as_deref() == Some(o.revision.as_str())));
        assert!(store.capabilities().snapshot_consistency);
        assert!(!store.capabilities().supports_guarded_mutation());
        let entry = &listing.objects[0];
        assert_eq!(store.head(&entry.id).unwrap(), *entry);
        assert_eq!(store.read(&entry.id).unwrap().len() as u64, entry.byte_length);
        assert_eq!(store.read_bounded(&entry.id, entry.byte_length - 1),
            Err(RemoteStoreError::ObjectTooLarge));
        assert_eq!(store.read_bounded(&entry.id, entry.byte_length).unwrap(),
            store.read(&entry.id).unwrap());
        assert_eq!(store.put(&entry.id, b"modified", &RemotePrecondition::Absent),
            Err(RemoteStoreError::PreconditionUnsupported));
        assert_eq!(store.delete(&entry.id, &RemotePrecondition::Absent),
            Err(RemoteStoreError::PreconditionUnsupported));
    }

    #[test]
    fn forged_cross_snapshot_or_ambiguous_cursors_fail_closed() {
        let store = view_three();
        let first = store.list_page(None, 2).unwrap();
        assert!(!first.complete);
        assert_eq!(first.objects.len(), 2);
        assert_eq!(first.snapshot_id, store.snapshot_id);
        let tail = store.list_page(first.next_cursor.as_deref(), 2).unwrap();
        assert!(tail.complete);
        assert_eq!(tail.objects.len(), 1);
        let other = S3VerifiedRevisionMetadataStore::new(
            VaultId::new(), "other:root".into(), 1024,
        ).unwrap();
        assert_eq!(other.list_page(first.next_cursor.as_deref(), 2),
            Err(RemoteStoreError::InvalidCursor));
        for cursor in [
            "other:1", "manifest-identity:verified-hash:0",
            "manifest-identity:verified-hash:03",
            "manifest-identity:verified-hash:3",
            "manifest-identity:verified-hash:-2", "manifest-identity:verified-hash:nan",
        ] {
            assert_eq!(store.list_page(Some(cursor), 2),
                Err(RemoteStoreError::InvalidCursor));
        }
        assert_eq!(store.list_page(None, 0), Err(RemoteStoreError::InvalidCursor));
        assert_eq!(store.list_page(None, 1001), Err(RemoteStoreError::InvalidCursor));
        assert_eq!(collect_verified_listing(&store, 1, 2),
            Err(RemoteStoreError::PageLimitExceeded));
        assert_eq!(store.head("blobs/not-a-revision"),
            Err(RemoteStoreError::NotFound));
    }

    #[test]
    fn rejects_invalid_bytes_and_missing_parent_without_treating_as_empty() {
        let doc = DocumentId::new();
        let (root, bytes) = fixture(doc, vec![], b"valid");
        let mut store = S3VerifiedRevisionMetadataStore::new(
            VaultId::new(), "root:valid".into(), 1024,
        ).unwrap();
        let mut changed = bytes.clone();
        changed.push(b' ');
        assert!(matches!(store.accept(root.clone(), changed),
            Err(S3HeadError::IntegrityMismatch)));
        let mut wrong = root.clone();
        wrong.document_id = DocumentId::new();
        assert!(matches!(store.accept(wrong, bytes.clone()),
            Err(S3HeadError::InvalidRevision)));
        let missing = fixture(doc, vec![RevisionId::new()], b"child");
        store.accept(missing.0, missing.1).unwrap();
        assert!(matches!(store.validate_complete_dag(),
            Err(S3HeadError::InvalidManifest)));
        assert!(store.accept(root.clone(), bytes).is_ok());
        assert!(matches!(S3VerifiedRevisionMetadataStore::new(
            VaultId::new(), "root".into(), 0,
        ),
            Err(S3HeadError::SnapshotBudgetExceeded)));
        assert!(matches!(S3VerifiedRevisionMetadataStore::new(
            VaultId::new(), "root".into(), MAX_S3_REVISION_METADATA_CACHE_BYTES + 1,
        ),
            Err(S3HeadError::SnapshotBudgetExceeded)));
    }

    #[test]
    fn budget_is_checked_before_cache_grows() {
        let doc = DocumentId::new();
        let (reference, bytes) = fixture(doc, vec![], b"safe");
        let budget = bytes.len() - 1;
        let mut store = S3VerifiedRevisionMetadataStore::new(
            VaultId::new(), "id:digest".into(), budget,
        ).unwrap();
        assert!(matches!(store.accept(reference, bytes),
            Err(S3HeadError::SnapshotBudgetExceeded)));
        assert_eq!(store.len(), 0);
        assert_eq!(store.total_bytes(), 0);
    }

    #[test]
    fn vault_bound_verified_inventory_preserves_both_offline_edit_branches() {
        let vault = VaultId::new();
        let document = DocumentId::new();
        let (root, root_json) = fixture(document, vec![], b"base");
        let (left, left_json) = fixture(document, vec![root.revision_id], b"laptop A");
        let (right, right_json) = fixture(document, vec![root.revision_id], b"laptop B");
        let mut view = S3VerifiedRevisionMetadataStore::new(
            vault, "verified-manifest:blake3".into(), 1024 * 1024,
        ).unwrap();

        // Hash-valid individual records are not yet a complete DAG or listing.
        assert!(matches!(
            view.verified_revision_inventory(), Err(S3HeadError::InvalidManifest)
        ));
        view.accept(left.clone(), left_json.clone()).unwrap();
        view.accept(right.clone(), right_json.clone()).unwrap();
        assert!(matches!(
            view.validate_complete_dag(), Err(S3HeadError::InvalidManifest)
        ));
        assert!(matches!(
            view.verified_revision_inventory(), Err(S3HeadError::InvalidManifest)
        ));
        view.accept(root.clone(), root_json.clone()).unwrap();
        view.validate_complete_dag().unwrap();

        let remote = view.verified_revision_inventory().unwrap();
        assert_eq!(remote.vault_id, vault);
        assert_eq!(remote.revisions.len(), 3);
        assert!(remote.complete);

        // Shared HAVE/WANT planner must not elect a winner or issue deletion:
        // the other laptop's sibling remains independent of our local edit.
        let mut dag = RevisionDag::new();
        for json in [&root_json, &left_json, &right_json] {
            let record: RevisionRecord = serde_json::from_slice(json).unwrap();
            dag.ingest(record).unwrap();
        }
        let local = RevisionInventory {
            vault_id: vault,
            snapshot_id: "verified-local-source".into(),
            complete: true,
            revisions: [root.revision_id, left.revision_id].into_iter().collect(),
        };
        let plan = plan_revision_exchange(&dag, &local, &remote).unwrap();
        assert!(plan.to_remote.revisions.is_empty());
        assert_eq!(plan.to_local.revisions, vec![right.revision_id]);
        assert_eq!(
            plan.to_local.candidate_blob_hashes,
            vec![blake3::hash(b"laptop B").to_hex().to_string()],
        );
        assert_eq!(dag.heads(document).len(), 2);

        let foreign = RevisionInventory {
            vault_id: VaultId::new(),
            ..local.clone()
        };
        assert_eq!(
            plan_revision_exchange(&dag, &foreign, &remote),
            Err(DeltaPlanError::VaultMismatch)
        );
        let incomplete = RevisionInventory {
            complete: false,
            ..local
        };
        assert_eq!(
            plan_revision_exchange(&dag, &incomplete, &remote),
            Err(DeltaPlanError::IncompleteInventory)
        );

        // Complete stores cannot be mutated or relabeled as new generations.
        assert!(matches!(
            view.accept(root, root_json), Err(S3HeadError::InvalidManifest)
        ));
        assert_eq!(view.verified_revision_inventory().unwrap(), remote);
    }

    #[test]
    fn cas_replay_plans_both_offline_siblings_without_rewriting_either_head() {
        use super::super::replan::{
            plan_verified_s3_revision_replay, S3ReplanError,
        };
        let vault = VaultId::new();
        let doc = DocumentId::new();
        let (root, root_json) = fixture(doc, vec![], b"base");
        let (alice, alice_json) = fixture(doc, vec![root.revision_id], b"alice");
        let (bob, bob_json) = fixture(doc, vec![root.revision_id], b"bob");
        let mut remote = S3VerifiedRevisionMetadataStore::new(
            vault, "verified-remote-root:hash".into(), 1024 * 1024,
        ).unwrap();
        remote.accept(root.clone(), root_json.clone()).unwrap();
        remote.accept(bob.clone(), bob_json).unwrap();
        // An individually valid revision is not a trusted remote inventory
        // until every parent is proven and the complete DAG is sealed.
        let mut local_dag = RevisionDag::new();
        for json in [&root_json, &alice_json] {
            local_dag.ingest(serde_json::from_slice(json).unwrap()).unwrap();
        }
        let local = RevisionInventory {
            vault_id: vault,
            snapshot_id: "pinned-local-dag".into(),
            complete: true,
            revisions: [root.revision_id, alice.revision_id].into_iter().collect(),
        };
        assert!(matches!(
            plan_verified_s3_revision_replay(&local_dag, &local, &remote),
            Err(S3ReplanError::Remote(S3HeadError::InvalidManifest))
        ));
        remote.validate_complete_dag().unwrap();
        let preview = plan_verified_s3_revision_replay(
            &local_dag, &local, &remote,
        ).unwrap();
        assert_eq!(preview.local_snapshot_id, local.snapshot_id);
        assert_eq!(preview.remote_snapshot_id, remote.snapshot_id());
        assert_eq!(preview.exchange.to_remote.revisions, vec![alice.revision_id]);
        assert_eq!(preview.exchange.to_local.revisions, vec![bob.revision_id]);
        assert_eq!(preview.conflicting_heads.get(&doc), Some(
            &[alice.revision_id, bob.revision_id].into_iter().collect()
        ));
        assert_eq!(preview.exchange.to_remote.candidate_blob_hashes,
            vec![blake3::hash(b"alice").to_hex().to_string()]);
        assert_eq!(preview.exchange.to_local.candidate_blob_hashes,
            vec![blake3::hash(b"bob").to_hex().to_string()]);
        // Pure planning never mutates even the remote projection.
        assert!(!remote.capabilities().supports_guarded_mutation());
        assert_eq!(remote.len(), 2);

        let foreign = RevisionInventory {
            vault_id: VaultId::new(),
            ..local.clone()
        };
        assert!(matches!(
            plan_verified_s3_revision_replay(&local_dag, &foreign, &remote),
            Err(S3ReplanError::Delta(DeltaPlanError::VaultMismatch))
        ));
        let incomplete = RevisionInventory { complete: false, ..local.clone() };
        assert!(matches!(
            plan_verified_s3_revision_replay(&local_dag, &incomplete, &remote),
            Err(S3ReplanError::Delta(DeltaPlanError::IncompleteInventory))
        ));
        let broken = RevisionInventory {
            revisions: [root.revision_id].into_iter().collect(),
            ..local.clone()
        };
        let plan = plan_verified_s3_revision_replay(&local_dag, &broken, &remote).unwrap();
        assert!(plan.exchange.to_local.revisions.contains(&bob.revision_id));
        assert!(plan.exchange.to_local.revisions.contains(&root.revision_id) == false);

        let mut colliding = RevisionDag::new();
        colliding.ingest(RevisionRecord {
            id: root.revision_id,
            document_id: doc,
            parents: vec![],
            operation: RevisionOperation::Content {
                path: SyncRelativePath::parse("notes/test.md").unwrap(),
                blob_hash: blake3::hash(b"spoofed-root").to_hex().to_string(),
            },
        }).unwrap();
        let old_root_only = RevisionInventory {
            revisions: [root.revision_id].into_iter().collect(),
            ..local
        };
        assert!(matches!(
            plan_verified_s3_revision_replay(&colliding, &old_root_only, &remote),
            Err(S3ReplanError::Dag(crate::sync::DagError::RevisionCollision))
        ));
    }

    #[test]
    fn duplicate_rejected_without_replacing_earlier_verified_bytes() {
        let vault = VaultId::new();
        let document = DocumentId::new();
        let (reference, bytes) = fixture(document, vec![], b"first");
        let mut view = S3VerifiedRevisionMetadataStore::new(
            vault, "manifest:hash".into(), 1024,
        ).unwrap();
        view.accept(reference.clone(), bytes.clone()).unwrap();
        let original_total = view.total_bytes();
        assert!(matches!(
            view.accept(reference.clone(), bytes.clone()),
            Err(S3HeadError::InvalidRevision)
        ));
        assert_eq!(view.total_bytes(), original_total);
        assert_eq!(view.len(), 1);
        assert_eq!(
            view.read(&format!("revisions/{}", reference.revision_id)).unwrap(),
            bytes
        );
        view.validate_complete_dag().unwrap();
        assert_eq!(view.verified_revision_inventory().unwrap().revisions.len(), 1);
    }
