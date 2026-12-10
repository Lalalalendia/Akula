async fn read_individual(
    client: &AwsS3ProbeClient,
    ns: &S3Keyspace,
    refs: &[S3RevisionRefV1],
    dag: &mut RevisionDag,
) {
    for r in refs {
        let json = client.get_bounded(
            &ns.immutable_revision_key(r.revision_id), 64 * 1024,
        ).await.unwrap();
        let parsed: RevisionRecord = serde_json::from_slice(&json.bytes).unwrap();
        let blob_hash = match &parsed.operation {
            RevisionOperation::Content { blob_hash, .. }
            | RevisionOperation::Rename { blob_hash, .. } => blob_hash,
            RevisionOperation::Tombstone { .. } => {
                let verified = verify_individual(r, &json.bytes, &[]).unwrap();
                dag.ingest(verified).unwrap();
                continue;
            }
        };
        let blob = client.get_bounded(
            &ns.immutable_blob_key(blob_hash).unwrap(), 64 * 1024,
        ).await.unwrap();
        let checked = verify_individual(r, &json.bytes, &blob.bytes).unwrap();
        dag.ingest(checked).unwrap();
    }
    assert_eq!(dag.pending_len(), 0);
}

async fn read_packs(
    client: &AwsS3ProbeClient,
    ns: &S3Keyspace,
    letter: &ChangeLetter,
    dag: &mut RevisionDag,
) {
    let mut seen = BTreeSet::new();
    let mut cursor = 0;
    for p in &letter.packs {
        let end = cursor + p.members;
        let descriptor = PackDescriptor {
            key: ns.immutable_blob_key(&p.digest).unwrap(),
            digest: p.digest.clone(),
            references: letter.revisions[cursor..end].to_vec(),
        };
        let payload = client.get_bounded(
            &descriptor.key, 512 * 1024,
        ).await.unwrap();
        ingest_verified_pack(&payload.bytes, &descriptor, dag, &mut seen).unwrap();
        cursor = end;
    }
    assert_eq!(cursor, letter.revisions.len());
    assert_eq!(seen.len(), cursor);
    assert_eq!(dag.pending_len(), 0);
}

fn report(
    method: &str,
    notes: usize,
    edits: usize,
    counts: S3TestIoCounts,
    elapsed_ms: u128,
    mode_objects: usize,
    mode_bytes: usize,
    letter_bytes: usize,
) {
    eprintln!("AKULA_COORD_AB {}", serde_json::json!({
        "method": method,
        "notes": notes,
        "edits": edits,
        "attempted_s3_get": counts.get,
        "attempted_s3_head": counts.head,
        "downloaded_payload_bytes": counts.payload_bytes,
        "elapsed_ms": elapsed_ms,
        "mode_required_immutable_objects": mode_objects,
        "mode_required_payload_bytes": mode_bytes,
        "letter_bytes": letter_bytes,
        "assurance": "test-only-trusted-fixture-read-only-no-file-gate"
    }));
}

async fn upload(
    client: &AwsS3ProbeClient,
    objects: BTreeMap<String, Vec<u8>>,
) {
    let mut jobs = tokio::task::JoinSet::new();
    for (key, bytes) in objects {
        let c = client.clone();
        jobs.spawn(async move {
            c.put_conditionally(
                &key, &bytes, S3PutCondition::IfAbsent,
            ).await.unwrap();
        });
        if jobs.len() >= 32 {
            jobs.join_next().await.unwrap().unwrap();
        }
    }
    while let Some(task) = jobs.join_next().await {
        task.unwrap();
    }
}

#[tokio::test]
#[ignore = "explicit disposable localhost MinIO coordinate/pack A/B"]
async fn minio_coord_letter_pack_merkle_ab() {
    let count: usize = std::env::var("AQ_COORD_BENCH_NOTES")
        .unwrap_or_else(|_| "64".into()).parse().unwrap();
    let edits: usize = std::env::var("AQ_COORD_BENCH_EDITS")
        .unwrap_or_else(|_| "7".into()).parse().unwrap();
    assert!((7..=10_000).contains(&count));
    assert!(edits <= count && edits <= MAX_BENCH_REVISIONS);
    let endpoint = std::env::var("AQ_S3_TEST_ENDPOINT").unwrap();
    assert!(
        endpoint.starts_with("http://127.0.0.1:")
            || endpoint.starts_with("http://localhost:"),
        "never use a real S3 account or user bucket for experimental packs",
    );

    let profile = S3ConnectionProfile {
        bucket: format!("akula-coord-{}", uuid::Uuid::new_v4().simple()),
        region: "us-east-1".to_owned(),
        endpoint: Some(endpoint),
        force_path_style: true,
    };
    let ns = S3Keyspace::new("akula/coord-test", VaultId::new()).unwrap();
    let client = AwsS3ProbeClient::connect(profile, ns.clone()).await.unwrap();
    client.client.create_bucket()
        .bucket(&client.bucket).send().await.unwrap();

    let mut old = Vec::with_capacity(count);
    let mut later = Vec::with_capacity(count);
    let mut prior_json = Vec::with_capacity(count);
    let mut changes = Vec::with_capacity(edits);
    let mut new_payload = BTreeMap::new();
    let mut pack_builder = PackBuilder::new();
    let mut packs = Vec::new();

    for i in 0..count {
        let (base, json, _) = note(i, false);
        prior_json.push(json);
        let entry = CellRecord { document_id: base.document_id, revisions: vec![base] };
        old.push(entry.clone());
        later.push(entry);
    }
    for j in 0..edits {
        let i = j * count / edits;
        let (r, json, blob) = note(i, true);
        later[i].revisions.push(r.clone());
        changes.push(r.clone());
        // Legacy per-object payload fixture; only updated objects are
        // uploaded, old revisions are presumed verified in local cache.
        new_payload.insert(ns.immutable_revision_key(r.revision_id), json.clone());
        let parsed: RevisionRecord = serde_json::from_slice(&json).unwrap();
        let hash = match parsed.operation {
            RevisionOperation::Content { blob_hash, .. } => blob_hash,
            _ => unreachable!(),
        };
        new_payload.insert(ns.immutable_blob_key(&hash).unwrap(), blob.clone());
        pack_builder.push(r, &json, &blob).unwrap();
        if pack_builder.len() == MAX_PACK_MEMBERS {
            packs.push(std::mem::replace(&mut pack_builder, PackBuilder::new())
                .seal(&ns).unwrap());
        }
    }
    if !pack_builder.is_empty() {
        packs.push(pack_builder.seal(&ns).unwrap());
    }

    let mut old_trees = Vec::new();
    let mut new_trees = Vec::new();
    for f in [7, 16, 32] {
        old_trees.push(build_tree(&ns, f, &old));
        new_trees.push(build_tree(&ns, f, &later));
    }
    let letter = ChangeLetter {
        schema: EXPERIMENT_SCHEMA,
        vault_id: ns.vault_id(),
        prior_seven_root_digest: old_trees[0].root.clone(),
        revisions: changes.clone(),
        packs: packs.iter().map(|(p, _)| LetterPack {
            digest: p.digest.clone(), members: p.references.len(),
        }).collect(),
        trees: [7, 16, 32].into_iter().zip(new_trees.iter())
            .map(|(fanout, tree)| LetterTree {
                fanout, root_digest: tree.root.clone(),
            }).collect(),
    };
    let letter_bytes = serde_json::to_vec(&letter).unwrap();
    assert!(letter_bytes.len() <= MAX_LETTER_BYTES);
    let letter_digest = blake3::hash(&letter_bytes).to_hex().to_string();
    let letter_key = ns.immutable_blob_key(&letter_digest).unwrap();

    // Publish everything as TEST-ONLY immutable, content-addressed blobs.
    // There is no production S3 schema change or mutable current-root CAS.
    // S3 PUT/write cost is counted separately from all read measurements.
    let individual_objects = 1 + new_payload.len();
    let individual_bytes = letter_bytes.len()
        + new_payload.values().map(Vec::len).sum::<usize>();
    let packed_objects = 1 + packs.len();
    let packed_bytes = letter_bytes.len()
        + packs.iter().map(|(_, bytes)| bytes.len()).sum::<usize>();
    let mut common_objects = new_payload;
    common_objects.insert(letter_key, letter_bytes.clone());
    for (descriptor, payload) in &packs {
        common_objects.insert(descriptor.key.clone(), payload.clone());
    }
    upload(&client, common_objects).await;

    let mut extra_writes = Vec::new();
    for (previous, changed) in old_trees.iter().zip(&new_trees) {
        let mut writes = BTreeMap::new();
        for (digest, bytes) in &changed.objects {
            if !previous.objects.contains_key(digest) {
                writes.insert(ns.immutable_blob_key(digest).unwrap(), bytes.clone());
            }
        }
        let count = writes.len();
        let bytes: usize = writes.values().map(Vec::len).sum();
        upload(&client, writes).await;
        extra_writes.push((count, bytes));
    }

    // The letter must retain all new immutable references and the correct
    // prior verified root; its digest is a TEST-ONLY caller-known commitment.
    let mut baseline = seeded_dag(&prior_json);
    let begin = client.test_io_snapshot();
    let started = Instant::now();
    let observed = read_letter(&client, &ns, &letter_digest, &old_trees[0].root).await;
    read_individual(&client, &ns, &observed.revisions, &mut baseline).await;
    assert_eq!(baseline.pending_len(), 0);
    assert_eq!(baseline.active_len(), count + edits);
    report("letter_individual", count, edits,
        client.test_io_snapshot().since(begin),
        started.elapsed().as_millis(), individual_objects, individual_bytes,
        letter_bytes.len());

    let mut batch_dag = seeded_dag(&prior_json);
    let begin = client.test_io_snapshot();
    let started = Instant::now();
    let observed = read_letter(&client, &ns, &letter_digest, &old_trees[0].root).await;
    read_packs(&client, &ns, &observed, &mut batch_dag).await;
    assert_eq!(batch_dag.active_len(), count + edits);
    report("letter_pack", count, edits,
        client.test_io_snapshot().since(begin),
        started.elapsed().as_millis(),
        packed_objects, packed_bytes, letter_bytes.len());

    for (i, f) in [7_u8, 16, 32].into_iter().enumerate() {
        let mut dag = seeded_dag(&prior_json);
        let begin = client.test_io_snapshot();
        let started = Instant::now();
        let observed = read_letter(&client, &ns, &letter_digest, &old_trees[0].root).await;
        let located = compare_remote_tree(
            &client, &ns, f, &old_trees[i],
            &observed.trees[i].root_digest,
        ).await.unwrap();
        let expected: BTreeMap<_, _> = observed.revisions.iter()
            .map(|r| (r.revision_id, r.clone())).collect();
        let received: BTreeMap<_, _> = located.iter()
            .map(|r| (r.revision_id, r.clone())).collect();
        assert_eq!(received, expected, "Merkle diff must preserve all changes");
        read_packs(&client, &ns, &observed, &mut dag).await;
        assert_eq!(dag.active_len(), count + edits);
        let (nodes, new_bytes) = extra_writes[i];
        report(&format!("merkle_{f}_pack"), count, edits,
            client.test_io_snapshot().since(begin),
            started.elapsed().as_millis(),
            packed_objects + nodes, packed_bytes + new_bytes, letter_bytes.len());
    }
}
