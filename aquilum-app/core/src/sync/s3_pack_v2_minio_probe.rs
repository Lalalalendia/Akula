//! SYNC-05d2h isolated live V2 root probe. Test compilation only.
//!
//! This is NOT a production publisher, data migrator or user file reader.
//! Every write is scoped to a randomly generated disposable localhost MinIO
//! vault and requires an actual server-enforced If-None-Match / If-Match.
//! The temporary SQLite WAL records only this fixture's uncertain root CAS.
//! No user workspace, deletion, GC, E2EE key custody or baseline is touched.

#[path = "s3_pack_v2_minio_probe/verification.rs"]
mod verification;
use verification::{read_verified_v2, upload_candidate};

use super::*;
use crate::sync::{
    DocumentId, RevisionDag, RevisionOperation, RevisionRecord, S3ContractError,
    S3HeadPointerV1, S3ManifestShardV1, SyncRelativePath,
    S3RemoteAnchorScope, S3PinnedV2ReadError, RegisteredReadAdmission,
    S3V2TrustedAnchorJournal, S3V2TrustAnchorOutcome,
    MAX_MANIFEST_BYTES, MAX_SHARD_BYTES,
};
use crate::sync::s3_transport::{
    AwsS3ProbeClient, S3ConnectionProfile, S3PutCondition, S3TransportError,
};
use rusqlite::{params, Connection, OptionalExtension};
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;
use std::sync::Arc;
use crate::app_core::{Core, CoreEvent};

type ProbeResult<T> = Result<T, String>;

fn require(ok: bool, why: &str) -> ProbeResult<()> {
    if ok { Ok(()) } else { Err(why.to_owned()) }
}

fn digest(bytes: &[u8]) -> String {
    blake3::hash(bytes).to_hex().to_string()
}

#[derive(Clone)]
struct SampleRevision {
    record: RevisionRecord,
    blob: Option<Vec<u8>>,
}

fn sample_revision(
    document_id: DocumentId,
    revision_id: RevisionId,
    parents: Vec<RevisionId>,
    content: Option<&[u8]>,
) -> SampleRevision {
    let path = SyncRelativePath::parse("notes/guarded-conflict.md").unwrap();
    let record = RevisionRecord {
        id: revision_id, document_id, parents,
        operation: match content {
            Some(bytes) => RevisionOperation::Content {
                path,
                blob_hash: digest(bytes),
            },
            None => RevisionOperation::Tombstone { path },
        },
    };
    SampleRevision { record, blob: content.map(|bytes| bytes.to_vec()) }
}

struct Candidate {
    head: S3PackedHeadV2,
    head_bytes: Vec<u8>,
    manifest: S3ManifestV1,
    pack_key: String,
    pack_hash: String,
}

struct ObservedV2 {
    head: S3PackedHeadV2,
    etag: String,
    root_bytes: Vec<u8>,
    dag: RevisionDag,
}

/// Durable test-only WAL for uncertainty after a V2 CAS write. It holds
/// exact proposed bytes and old ETag. No committed sync baseline is stored.
struct V2ProbeJournal { db: Connection }

fn validate_fixture_intent(ns: &S3Keyspace, expected_etag: Option<&str>, root_json: &[u8]) -> ProbeResult<()> {
    let proposed = S3PackedHeadV2::decode(ns, root_json)
        .map_err(|e| format!("invalid journal root: {e:?}"))?;
    require((proposed.generation() == 1) == expected_etag.is_none(),
        "V2 journal missing CAS condition")?;
    if let Some(value) = expected_etag {
        require(!value.is_empty() && value.len() <= 256,
            "invalid previous ETag")?;
    }
    Ok(())
}

impl V2ProbeJournal {
    fn open(path: &Path) -> ProbeResult<Self> {
        let db = Connection::open(path).map_err(|e| format!("{e}"))?;
        db.execute_batch(
            "PRAGMA journal_mode=WAL; PRAGMA synchronous=FULL;
             PRAGMA foreign_keys=ON; PRAGMA busy_timeout=5000;
             CREATE TABLE IF NOT EXISTS v2_test_root_attempt (
               op TEXT PRIMARY KEY NOT NULL,
               vault TEXT NOT NULL, remote_key TEXT NOT NULL,
               expected_etag TEXT, root_hash TEXT NOT NULL,
               root_json BLOB NOT NULL, observed_etag TEXT
             );",
        ).map_err(|e| format!("{e}"))?;
        Ok(Self { db })
    }

    fn prepare(
        &mut self, op: OperationId, ns: &S3Keyspace,
        expected_etag: Option<&str>, root_json: &[u8],
    ) -> ProbeResult<()> {
        validate_fixture_intent(ns, expected_etag, root_json)?;
        let hash = digest(root_json);
        let tx = self.db.transaction().map_err(|e| format!("{e}"))?;
        let old: Option<(String,String,Option<String>,String,Vec<u8>)> = tx.query_row(
            "SELECT vault,remote_key,expected_etag,root_hash,root_json
               FROM v2_test_root_attempt WHERE op=?1",
            params![op.to_string()],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?)),
        ).optional().map_err(|e| format!("{e}"))?;
        if let Some((vault,key,old_etag,old_hash,old_json)) = old {
            require(vault == ns.vault_id().to_string()
                && key == ns.current_head_key()
                && old_etag.as_deref() == expected_etag
                && old_hash == hash && old_json == root_json,
                "operation id reused with different vault, ETag or root bytes")?;
        } else {
            tx.execute(
                "INSERT INTO v2_test_root_attempt
                 (op,vault,remote_key,expected_etag,root_hash,root_json)
                 VALUES(?1,?2,?3,?4,?5,?6)",
                params![
                    op.to_string(), ns.vault_id().to_string(),
                    ns.current_head_key(), expected_etag, hash, root_json
                ],
            ).map_err(|e| format!("{e}"))?;
        }
        tx.commit().map_err(|e| format!("{e}"))?;
        Ok(())
    }

    fn is_observed(&self, op: OperationId) -> ProbeResult<bool> {
        let value: Option<Option<String>> = self.db.query_row(
            "SELECT observed_etag FROM v2_test_root_attempt WHERE op=?1",
            params![op.to_string()], |row| row.get(0),
        ).optional().map_err(|e| format!("{e}"))?;
        Ok(value.flatten().is_some())
    }

    async fn recover_verified(
        &mut self,
        op: OperationId,
        ns: &S3Keyspace,
        client: &AwsS3ProbeClient,
    ) -> ProbeResult<()> {
        let original: (String,String,String,Vec<u8>) = self.db.query_row(
            "SELECT vault,remote_key,root_hash,root_json
               FROM v2_test_root_attempt WHERE op=?1",
            params![op.to_string()],
            |r| Ok((r.get(0)?,r.get(1)?,r.get(2)?,r.get(3)?)),
        ).map_err(|e| format!("no durable V2 intent: {e}"))?;
        require(original.0 == ns.vault_id().to_string()
            && original.1 == ns.current_head_key()
            && original.2 == digest(&original.3),
            "durable V2 receipt identity corruption")?;
        // First verify the *whole* remote V2 manifest/index/pack and its
        // unchanged root ETag, not just an arbitrary matching pointer JSON.
        let observed = read_verified_v2(client, ns).await?;
        require(original.3 == observed.root_bytes
            && observed.head.encode(ns).map_err(|e| format!("{e:?}"))?
                == original.3,
            "different current root: lost ACK may not be retried blindly")?;
        let updated = self.db.execute(
            "UPDATE v2_test_root_attempt SET observed_etag=?2
               WHERE op=?1 AND (observed_etag IS NULL OR observed_etag=?2)",
            params![op.to_string(), observed.etag],
        ).map_err(|e| format!("receipt verification failed: {e}"))?;
        require(updated == 1 && self.is_observed(op)?,
            "conflicting persisted V2 receipt or unknown acknowledgement")?;
        Ok(())
    }
}

/// Tests true S3 conditional CAS, independent validation, competing offline
/// branches and unknown-ACK restart against a disposable localhost MinIO.
/// This is intentionally NOT named live_minio_ to avoid duplicate execution
/// in the existing broad SDK smoke suite.
#[tokio::test]
#[ignore = "explicit disposable loopback-only MinIO V2 CAS/receipt acceptance"]
async fn minio_v2_pack_root_cas_two_clients_and_lost_ack() {
    let endpoint = std::env::var("AQ_S3_TEST_ENDPOINT")
        .expect("explicit localhost MinIO endpoint required");
    assert!(
        endpoint.starts_with("http://127.0.0.1:")
            || endpoint.starts_with("http://localhost:"),
        "never run the V2 write probe against public S3"
    );
    let ns = S3Keyspace::new("akula-sync/v2-guarded-cas-probe", VaultId::new()).unwrap();
    let profile = S3ConnectionProfile {
        bucket: "akula-v2-cas-test".into(),
        region: "us-east-1".into(),
        endpoint: Some(endpoint),
        force_path_style: true,
    };
    let scope = S3RemoteAnchorScope::new(
        "desktop-v2", "isolated-test-account", &profile, &ns,
    ).unwrap();
    let a = AwsS3ProbeClient::connect(profile.clone(), ns.clone()).await.unwrap();
    let b = AwsS3ProbeClient::connect(profile.clone(), ns.clone()).await.unwrap();
    // Direct bucket creation is confined to this disposable local server.
    let shared = aws_config::defaults(aws_config::BehaviorVersion::latest())
        .region(aws_config::Region::new("us-east-1")).load().await;
    let bootstrap = aws_sdk_s3::Client::from_conf(
        aws_sdk_s3::config::Builder::from(&shared)
            .force_path_style(true)
            .endpoint_url(std::env::var("AQ_S3_TEST_ENDPOINT").unwrap())
            .build(),
    );
    bootstrap.create_bucket().bucket("akula-v2-cas-test")
        .send().await.unwrap();

    let doc = DocumentId::new();
    let id0 = RevisionId::new();
    let left = RevisionId::new();
    let right = RevisionId::new();
    let deletion = RevisionId::new();
    let original = sample_revision(doc, id0, vec![], Some(b"original file"));
    let winner_edits = vec![
        original.clone(),
        sample_revision(doc, left, vec![id0], Some(b"left client changed text")),
        sample_revision(doc, deletion, vec![id0], None),
    ];
    let loser_edits = vec![
        original.clone(),
        sample_revision(doc, right, vec![id0], Some(b"other offline edit")),
    ];
    let first = upload_candidate(&a, &ns, None, &[original]).await.unwrap();
    let dir = tempfile::tempdir().unwrap();
    // Only disposable, registered test root + *separate* app-private data.
    let local_root = dir.path().join("markdown-workspace");
    let private_data = dir.path().join("private-appdata");
    std::fs::create_dir_all(&local_root).unwrap();
    std::fs::create_dir_all(&private_data).unwrap();
    let core = Core::open(&private_data, Arc::new(|_: CoreEvent| {}));
    core.ui_state.resolve_workspace(local_root.to_str().unwrap(), 1).unwrap();
    let admission = RegisteredReadAdmission::open(&core, &local_root).unwrap();
    let durable_db = private_data.join("v2-trusted-roots.sqlite");
    let mut durable = S3V2TrustedAnchorJournal::open(&admission, &durable_db)
        .unwrap();
    assert!(durable.load(&scope).unwrap().is_none());
    let genesis_db = dir.path().join("genesis.sqlite");
    let op1 = OperationId::new();
    let mut journal = V2ProbeJournal::open(&genesis_db).unwrap();
    journal.prepare(op1, &ns, None, &first.head_bytes).unwrap();
    let written = a.put_conditionally(
        &ns.current_head_key(), &first.head_bytes, S3PutCondition::IfAbsent,
    ).await.unwrap();
    let initial_observed = read_verified_v2(&b, &ns).await.unwrap();
    assert_eq!(initial_observed.head, first.head);
    assert_eq!(initial_observed.etag, written.etag);
    assert_eq!(initial_observed.dag.heads(doc), BTreeSet::from([id0]));
    // Exercise production-compiled, scope-bound V2 *observer*, not only
    // the historic test-local readback routine.
    let first_preview = b.inspect_explicitly_pinned_v2_read_only(
        &scope, &first.head, &written.etag, None,
    ).await.unwrap();
    assert_eq!(first_preview.generation, 1);
    assert_eq!(first_preview.verified_revisions, 1);
    assert_eq!(first_preview.verified_packs, 1);
    assert!(first_preview.requires_explicit_file_gate_review);
    // Initial trusted hash is from the independently constructed local
    // genesis fixture, NOT from the untrusted remote response. The full
    // V2 read proof must be pinned to the identical root, ETag and scope.
    let out_of_band_digest = first.head.digest(&ns).unwrap();
    assert_eq!(durable.enroll_verified_genesis(
        &scope, &out_of_band_digest, &first.head,
        &written.etag, &first_preview,
    ).unwrap(), S3V2TrustAnchorOutcome::Inserted);
    drop(durable);
    let mut durable = S3V2TrustedAnchorJournal::open(&admission, &durable_db)
        .unwrap();
    let saved_genesis = durable.inspect_saved_root(&b, &scope).await.unwrap();
    assert_eq!(saved_genesis.generation, 1);
    journal.recover_verified(op1, &ns, &b).await.unwrap();
    assert!(journal.is_observed(op1).unwrap());

    // Both devices inspect the *same* verified genesis validator. Uploading
    // both immutable histories is harmless before the single CAS winner.
    let winning = upload_candidate(&a, &ns, Some(&first), &winner_edits)
        .await.unwrap();
    let losing = upload_candidate(&b, &ns, Some(&first), &loser_edits)
        .await.unwrap();
    assert_ne!(winning.head_bytes, losing.head_bytes);
    assert_eq!(winning.head.generation(), 2);
    let intent_winner = OperationId::new();
    let intent_loser = OperationId::new();
    let winner_db = dir.path().join("winner.sqlite");
    let loser_db = dir.path().join("loser.sqlite");
    let mut owner = V2ProbeJournal::open(&winner_db).unwrap();
    let mut competing = V2ProbeJournal::open(&loser_db).unwrap();
    owner.prepare(intent_winner, &ns, Some(&written.etag), &winning.head_bytes)
        .unwrap();
    competing.prepare(intent_loser, &ns, Some(&written.etag), &losing.head_bytes)
        .unwrap();
    assert!(competing.prepare(intent_loser, &ns,
        Some(&written.etag), &winning.head_bytes).is_err());
    drop(owner);
    drop(competing);

    // CAS succeeds at the server, but simulate the process losing its HTTP
    // success ACK. A restarted WAL must read all remote content before
    // considering the exact original root observed.
    let _ack_lost = a.put_conditionally(
        &ns.current_head_key(), &winning.head_bytes,
        S3PutCondition::IfMatch(written.etag.clone()),
    ).await.unwrap();
    let mut after_restart = V2ProbeJournal::open(&winner_db).unwrap();
    assert!(!after_restart.is_observed(intent_winner).unwrap());
    after_restart.recover_verified(intent_winner, &ns, &b).await.unwrap();
    assert!(after_restart.is_observed(intent_winner).unwrap());
    let observed = read_verified_v2(&b, &ns).await.unwrap();
    assert_eq!(observed.head, winning.head);
    assert_eq!(observed.dag.heads(doc), BTreeSet::from([left, deletion]));
    let v2_preview = b.inspect_explicitly_pinned_v2_read_only(
        &scope, &winning.head, &_ack_lost.etag, Some(&first.head),
    ).await.unwrap();
    assert_eq!(v2_preview.generation, 2);
    assert_eq!(v2_preview.verified_revisions, 3);
    assert_eq!(v2_preview.verified_packs, 1);
    assert_eq!(v2_preview.document_head_count, 2);
    assert_eq!(durable.record_verified_successor(
        &scope, &winning.head, &_ack_lost.etag, &v2_preview,
    ).unwrap(), S3V2TrustAnchorOutcome::Advanced);
    drop(durable);
    let durable = S3V2TrustedAnchorJournal::open(&admission, &durable_db)
        .unwrap();
    let saved_current = durable.inspect_saved_root(&b, &scope).await.unwrap();
    assert_eq!(saved_current.generation, 2);
    assert_eq!(saved_current.verified_revisions, 3);
    assert!(matches!(
        b.inspect_explicitly_pinned_v2_read_only(
            &scope, &winning.head, &_ack_lost.etag, None,
        ).await, Err(S3PinnedV2ReadError::MissingTrustedRoot)
    ));
    assert!(matches!(
        b.inspect_explicitly_pinned_v2_read_only(
            &scope, &winning.head, "wrong-validator", Some(&first.head),
        ).await, Err(S3PinnedV2ReadError::RootChanged)
    ));
    assert!(matches!(
        b.inspect_explicitly_pinned_v2_read_only(
            &scope, &first.head, &written.etag, None,
        ).await, Err(S3PinnedV2ReadError::RootChanged)
    ));

    // A stale second writer must fail at the S3 server; it cannot overwrite
    // the first writer's root or treat a losing branch as a deletion.
    assert_eq!(
        b.put_conditionally(
            &ns.current_head_key(), &losing.head_bytes,
            S3PutCondition::IfMatch(written.etag),
        ).await.err(),
        Some(S3TransportError::PreconditionFailed),
    );
    let mut rejected = V2ProbeJournal::open(&loser_db).unwrap();
    assert!(!rejected.is_observed(intent_loser).unwrap());
    assert!(rejected.recover_verified(intent_loser, &ns, &a).await.is_err());
    assert!(!rejected.is_observed(intent_loser).unwrap());
    assert_eq!(read_verified_v2(&a, &ns).await.unwrap().head, winning.head);
    let loser_pack = b.get_bounded(&losing.pack_key, MAX_PACK_V2_BYTES as u64)
        .await.unwrap();
    assert_eq!(loser_pack.blake3, losing.pack_hash);
    assert!(loser_pack.bytes.len() > 10);

    // The V2 root never gains cross-vault or legacy V1 authority.
    let foreign = S3Keyspace::new(
        "akula-sync/v2-guarded-cas-probe", VaultId::new(),
    ).unwrap();
    assert_eq!(
        S3PackedHeadV2::decode(&foreign, &winning.head_bytes),
        Err(S3PackIndexV2Error::ForeignVault),
    );
    let foreign_scope = S3RemoteAnchorScope::new(
        "desktop-v2", "isolated-test-account", &profile, &foreign,
    ).unwrap();
    let before_scope_failure = b.test_io_snapshot();
    assert!(matches!(
        b.inspect_explicitly_pinned_v2_read_only(
            &foreign_scope, &winning.head, &_ack_lost.etag, Some(&first.head),
        ).await, Err(S3PinnedV2ReadError::ScopeMismatch)
    ));
    let after_scope_failure = b.test_io_snapshot();
    assert_eq!(before_scope_failure, after_scope_failure,
        "wrong connected vault must fail before making ANY network request");
    // A profile rebinding to an entirely different bucket must be refused
    // before any AWS call, even when the VaultId and root pin are unchanged.
    let switched_profile = S3ConnectionProfile {
        bucket: "akula-unrelated-bucket".into(), ..profile.clone()
    };
    let switched_scope = S3RemoteAnchorScope::new(
        "desktop-v2", "isolated-test-account", &switched_profile, &ns,
    ).unwrap();
    let before_profile_failure = b.test_io_snapshot();
    assert!(matches!(
        b.inspect_explicitly_pinned_v2_read_only(
            &switched_scope, &winning.head, &_ack_lost.etag, Some(&first.head),
        ).await, Err(S3PinnedV2ReadError::ScopeMismatch)
    ));
    assert_eq!(before_profile_failure, b.test_io_snapshot(),
        "switched S3 profile must fail without a network request");
    assert!(matches!(
        b.inspect_explicitly_pinned_v2_read_only(
            &scope, &winning.head, &_ack_lost.etag, Some(&winning.head),
        ).await, Err(S3PinnedV2ReadError::InvalidAncestry)
    ));
    assert!(matches!(
        S3HeadPointerV1::decode(&winning.head_bytes, &ns),
        Err(S3ContractError::InvalidRoot | S3ContractError::UnsupportedRootSchema),
    ));

    // Tamper equal-length pack bytes in the throwaway test bucket. Even
    // without rewriting the immutable index the complete read MUST refuse.
    let current_packet = a.get_bounded(&winning.pack_key, MAX_PACK_V2_BYTES as u64)
        .await.unwrap();
    let altered = vec![b'!'; current_packet.bytes.len()];
    a.put_conditionally(
        &winning.pack_key, &altered,
        S3PutCondition::IfMatch(current_packet.object.etag),
    ).await.unwrap();
    assert!(read_verified_v2(&b, &ns).await.is_err());
    assert!(b.inspect_explicitly_pinned_v2_read_only(
        &scope, &winning.head, &_ack_lost.etag, Some(&first.head),
    ).await.is_err());
    assert!(durable.inspect_saved_root(&b, &scope).await.is_err());
    // Previously recorded intent is never a user's confirmed sync baseline.
    assert!(after_restart.recover_verified(intent_winner, &ns, &b).await.is_err());
    eprintln!(
        "AKULA_V2_CAS_PROBE verified_genesis=true competing_cas_held=true \
         lost_ack_recovered_from_sqlite=true conflicting_revision_preserved=true \
         tampered_immutable_pack_rejected=true user_files_touched=0"
    );
}
