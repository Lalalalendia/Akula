//! Independent immutable fixture encoding and V2 verification for disposable MinIO tests.
use super::*;

async fn put_verified_immutable(
    client: &AwsS3ProbeClient,
    key: &str,
    bytes: &[u8],
) -> ProbeResult<()> {
    client.put_conditionally(key, bytes, S3PutCondition::IfAbsent)
        .await.map_err(|e| format!("immutable IfAbsent failed: {e:?}"))?;
    let observed = client.get_bounded(key, bytes.len() as u64).await
        .map_err(|e| format!("immutable readback failed: {e:?}"))?;
    require(observed.bytes == bytes && observed.blake3 == digest(bytes),
        "immutable readback bytes/digest do not match")
}

/// Each candidate owns a new immutable manifest, V2 index and pack. Even the
/// losing CAS branch is never remotely deleted or treated as local deletion.
pub(super) async fn upload_candidate(
    client: &AwsS3ProbeClient,
    ns: &S3Keyspace,
    predecessor: Option<&Candidate>,
    revisions: &[SampleRevision],
) -> ProbeResult<Candidate> {
    let (descriptor, mut refs, pack_key, pack_hash) = upload_fixture_pack(client, ns, revisions).await?;

    refs.sort_by_key(|r| r.revision_id);
    let shard = S3ManifestShardV1::new(ns, OperationId::new(), refs)
        .map_err(|e| format!("invalid V1 revision shard: {e:?}"))?;
    let shard_bytes = shard.encode(ns).map_err(|e| format!("{e:?}"))?;
    put_verified_immutable(
        client, &ns.immutable_manifest_key(shard.shard_id), &shard_bytes,
    ).await?;

    let generation = predecessor.map_or(1, |prior| prior.head.generation() + 1);
    let parent = predecessor.map(|prior| (
        prior.manifest.manifest_id,
        prior.manifest.digest(ns).unwrap(),
    ));
    let manifest = S3ManifestV1::new(
        ns, OperationId::new(), generation, parent,
        vec![shard.reference(ns).map_err(|e| format!("{e:?}"))?],
    ).map_err(|e| format!("invalid V1 manifest: {e:?}"))?;
    let manifest_bytes = manifest.encode(ns).map_err(|e| format!("{e:?}"))?;
    put_verified_immutable(
        client, &ns.immutable_manifest_key(manifest.manifest_id), &manifest_bytes,
    ).await?;
    let manifest_hash = digest(&manifest_bytes);

    let (index_id, index_bytes) = upload_fixture_index(client, ns, generation, manifest.manifest_id, &manifest_hash, descriptor).await?;

    let head = S3PackedHeadV2::new(
        ns, generation, manifest.manifest_id, &manifest_hash,
        index_id, &digest(&index_bytes),
        predecessor.map(|prior| prior.head.digest(ns).unwrap()),
    ).map_err(|e| format!("invalid V2 head: {e:?}"))?;
    let head_bytes = head.encode(ns).map_err(|e| format!("{e:?}"))?;
    if let Some(prior) = predecessor {
        require(head.is_direct_successor_of(ns, &prior.head),
            "invalid two-client V2 predecessor relation")?;
        require(manifest.is_successor_of(
            &prior.manifest, &prior.manifest.digest(ns).unwrap(),
        ), "V1 manifest predecessor was replaced")?;
    }
    Ok(Candidate { head, head_bytes, manifest, pack_key, pack_hash })
}

async fn pinned_manifest_refs(
    client: &AwsS3ProbeClient,
    ns: &S3Keyspace,
    id: OperationId,
    expected_hash: &str,
) -> ProbeResult<(S3ManifestV1, BTreeMap<RevisionId, S3RevisionRefV1>)> {
    let root = client.get_bounded(
        &ns.immutable_manifest_key(id), MAX_MANIFEST_BYTES as u64,
    ).await.map_err(|e| format!("manifest read failed: {e:?}"))?;
    require(root.blake3 == expected_hash, "manifest digest mismatch")?;
    let manifest = S3ManifestV1::decode(ns, id, &root.bytes)
        .map_err(|e| format!("invalid pinned manifest: {e:?}"))?;
    let mut references = BTreeMap::new();
    for shard_ref in &manifest.shards {
        let bytes = client.get_bounded(
            &ns.immutable_manifest_key(shard_ref.shard_id),
            MAX_SHARD_BYTES as u64,
        ).await.map_err(|e| format!("manifest shard read: {e:?}"))?;
        require(bytes.blake3 == shard_ref.shard_blake3,
            "manifest shard digest mismatch")?;
        let shard = S3ManifestShardV1::decode(ns, shard_ref.shard_id, &bytes.bytes)
            .map_err(|e| format!("invalid manifest shard: {e:?}"))?;
        require(
            shard.revisions.len() == shard_ref.count as usize
            && shard.revisions.first().map(|r| r.revision_id)
                == Some(shard_ref.first_revision)
            && shard.revisions.last().map(|r| r.revision_id)
                == Some(shard_ref.last_revision),
            "manifest shard boundaries mismatch",
        )?;
        for record in shard.revisions {
            require(references.insert(record.revision_id, record).is_none(),
                "duplicate pinned manifest revision")?;
        }
    }
    require(references.len() == manifest.total_revisions as usize,
        "manifest revision count mismatch")?;
    Ok((manifest, references))
}

/// Validate all framing, offsets and BLAKE3 member digests independently of
/// the caller's V2 index. No writable handles are returned.
fn verify_pack_members(
    bytes: &[u8],
    desc: &S3PackDescriptorV2,
    dag: &mut RevisionDag,
    seen: &mut BTreeSet<RevisionId>,
) -> ProbeResult<()> {
    require(bytes.len() == desc.pack_bytes as usize
        && digest(bytes) == desc.pack_blake3, "pack hash or length mismatch")?;
    require(bytes.len() >= 10 && &bytes[..8] == b"AKPKEXP1",
        "pack header mismatch")?;
    let count = u16::from_le_bytes([bytes[8], bytes[9]]) as usize;
    require(count == desc.members.len(), "pack member count mismatch")?;
    let mut cursor = 10_usize;
    for member in &desc.members {
        let record = decode_fixture_member(bytes, &mut cursor, member)?;
        require(seen.insert(record.id), "duplicate packed revision identity")?;
        dag.ingest(record).map_err(|e| format!("invalid packed DAG parent: {e:?}"))?;
    }
    require(cursor == bytes.len(), "pack has unreferenced trailing bytes")?;
    Ok(())
}

/// A fully V2-pinned READ from the one test vault. Root ETag and bytes are
/// rechecked *after* all immutable references; modified S3 root means Hold.
/// An authenticated provider CAS root is required; ETags are never digests.
/// Not a RemoteStore, not an approval to write or delete local notes.
pub(super) async fn read_verified_v2(
    client: &AwsS3ProbeClient,
    ns: &S3Keyspace,
) -> ProbeResult<ObservedV2> {
    let root_key = ns.current_head_key();
    let start = client.get_bounded(&root_key, MAX_PACK_V2_ROOT_BYTES as u64)
        .await.map_err(|e| format!("current V2 root read: {e:?}"))?;
    let head = S3PackedHeadV2::decode(ns, &start.bytes)
        .map_err(|e| format!("invalid remote V2 root: {e:?}"))?;
    // A legacy V1 client must HOLD, never infer an empty snapshot.
    require(S3HeadPointerV1::decode(&start.bytes, ns).is_err(),
        "V2 root was accepted by V1 reader")?;
    let (manifest, current_refs) = pinned_manifest_refs(
        client, ns, head.manifest_id, &head.manifest_blake3,
    ).await?;
    verify_fixture_lineage(client, ns, &manifest, &current_refs).await?;

    let shard_bytes = read_fixture_index(client, ns, &head, &manifest, &current_refs).await?;

    let dag = read_fixture_packs(client, ns, &manifest, &current_refs, shard_bytes).await?;

    let end = client.get_bounded(&root_key, MAX_PACK_V2_ROOT_BYTES as u64)
        .await.map_err(|e| format!("current root post-read: {e:?}"))?;
    require(end.bytes == start.bytes && end.object.etag == start.object.etag,
        "current root changed during V2 verification")?;
    Ok(ObservedV2 {
        head, etag: start.object.etag, root_bytes: start.bytes, dag,
    })
}

async fn upload_fixture_pack(client: &AwsS3ProbeClient, ns: &S3Keyspace, revisions: &[SampleRevision]) -> ProbeResult<(S3PackDescriptorV2, Vec<S3RevisionRefV1>, String, String)> {
    require(!revisions.is_empty() && revisions.len() <= MAX_PACK_V2_MEMBERS_PER_PACK,
        "invalid candidate revision count")?;
    let mut packed = b"AKPKEXP1".to_vec();
    packed.extend_from_slice(&(revisions.len() as u16).to_le_bytes());
    let mut refs = Vec::new();
    let mut pack_members = Vec::new();
    for entry in revisions {
        let json = serde_json::to_vec(&entry.record)
            .map_err(|e| format!("revision serialization: {e}"))?;
        let body = entry.blob.as_deref().unwrap_or_default();
        let reference = S3RevisionRefV1 {
            revision_id: entry.record.id,
            document_id: entry.record.document_id,
            revision_blake3: digest(&json),
            blob_bytes: entry.blob.as_ref().map(|v| v.len() as u64),
        };
        packed.extend_from_slice(&(json.len() as u32).to_le_bytes());
        packed.extend_from_slice(&(body.len() as u32).to_le_bytes());
        packed.extend_from_slice(&json);
        packed.extend_from_slice(body);
        pack_members.push((reference.clone(), json.len() as u32));
        refs.push(reference);
    }
    let pack_hash = digest(&packed);
    let descriptor = S3PackDescriptorV2::from_lengths(pack_hash.clone(), pack_members)
        .map_err(|e| format!("invalid fixture pack offsets: {e:?}"))?;
    require(descriptor.pack_bytes as usize == packed.len(), "pack size mismatch")?;
    let pack_key = ns.immutable_blob_key(&pack_hash)
        .map_err(|e| format!("invalid pack key: {e:?}"))?;
    put_verified_immutable(client, &pack_key, &packed).await?;
    Ok((descriptor, refs, pack_key, pack_hash))
}

async fn upload_fixture_index(client: &AwsS3ProbeClient, ns: &S3Keyspace, generation: u64, manifest_id: OperationId, manifest_hash: &str, descriptor: S3PackDescriptorV2) -> ProbeResult<(OperationId, Vec<u8>)> {
    let pack_shard = S3PackIndexShardV2::new(
        ns, OperationId::new(), vec![descriptor],
    ).map_err(|e| format!("invalid V2 pack shard: {e:?}"))?;
    let pack_shard_bytes = pack_shard.encode(ns).map_err(|e| format!("{e:?}"))?;
    put_verified_immutable(
        client, &ns.immutable_manifest_key(pack_shard.shard_id), &pack_shard_bytes,
    ).await?;
    let index = S3PackIndexRootV2::new(
        ns, OperationId::new(), generation, manifest_id,
        manifest_hash.to_owned(),
        vec![pack_shard.reference(ns).map_err(|e| format!("{e:?}"))?],
    ).map_err(|e| format!("invalid V2 index: {e:?}"))?;
    let index_bytes = index.encode(ns).map_err(|e| format!("{e:?}"))?;
    put_verified_immutable(
        client, &ns.immutable_manifest_key(index.index_id), &index_bytes,
    ).await?;
    Ok((index.index_id, index_bytes))
}

fn decode_fixture_member(bytes: &[u8], cursor: &mut usize, member: &S3PackMemberV2) -> ProbeResult<RevisionRecord> {
    let head = bytes.get(*cursor..*cursor+8)
        .ok_or_else(|| "truncated pack frame".to_owned())?;
    let rev_len = u32::from_le_bytes(head[..4].try_into().unwrap()) as usize;
    let blob_len = u32::from_le_bytes(head[4..8].try_into().unwrap()) as usize;
    require(rev_len == member.revision_len as usize
        && member.revision_offset as usize == *cursor + 8
        && member.reference.blob_bytes == if member.blob_offset.is_none() {
            None
        } else { Some(blob_len as u64) },
        "pack member frame offsets/lengths disagree")?;
    *cursor += 8;
    let revision_json = bytes.get(*cursor..*cursor+rev_len)
        .ok_or_else(|| "truncated revision JSON".to_owned())?;
    require(digest(revision_json) == member.reference.revision_blake3,
        "revision JSON BLAKE3 mismatch")?;
    *cursor += rev_len;
    require(member.blob_offset.map(|x| x as usize) == if
        member.reference.blob_bytes.is_some()
    {Some(*cursor)} else {None}, "pack blob offset mismatch")?;
    let blob = bytes.get(*cursor..*cursor+blob_len)
        .ok_or_else(|| "truncated blob".to_owned())?;
    *cursor += blob_len;
    let record: RevisionRecord = serde_json::from_slice(revision_json)
        .map_err(|e| format!("invalid revision JSON: {e}"))?;
    require(record.id == member.reference.revision_id
        && record.document_id == member.reference.document_id,
        "wrong revision or document identity")?;
    verify_fixture_blob(&record, member, blob)?;
    Ok(record)
}

fn verify_fixture_blob(record: &RevisionRecord, member: &S3PackMemberV2, blob: &[u8]) -> ProbeResult<()> {
    match &record.operation {
        RevisionOperation::Content { ref blob_hash, .. }
        | RevisionOperation::Rename { ref blob_hash, .. } => {
            require(member.reference.blob_bytes == Some(blob.len() as u64)
                && digest(blob).as_str() == blob_hash.as_str(), "blob content integrity failure")?;
        },
        RevisionOperation::Tombstone { .. } => {
            require(blob.len() == 0 && member.reference.blob_bytes.is_none(),
                "tombstone illegally acquired blob")?;
        },
    }
    Ok(())
}

async fn verify_fixture_lineage(client: &AwsS3ProbeClient, ns: &S3Keyspace, manifest: &S3ManifestV1, current_refs: &BTreeMap<RevisionId,S3RevisionRefV1>) -> ProbeResult<()> {
    if let (Some(parent_id), Some(parent_hash)) = (
        manifest.previous_manifest_id, manifest.previous_manifest_blake3.as_deref()
    ) {
        let (parent, parent_refs) = pinned_manifest_refs(
            client, ns, parent_id, parent_hash,
        ).await?;
        require(manifest.is_successor_of(&parent, parent_hash),
            "invalid immutable manifest lineage")?;
        require(parent_refs.iter().all(|(id, ref_old)|
            current_refs.get(id) == Some(ref_old)),
            "a V2 generation dropped or rewrote existing revision history")?;
    } else {
        require(manifest.generation == 1, "missing immutable manifest ancestor")?;
    }
    Ok(())
}

async fn read_fixture_index(client: &AwsS3ProbeClient, ns: &S3Keyspace, head: &S3PackedHeadV2, manifest: &S3ManifestV1, current_refs: &BTreeMap<RevisionId,S3RevisionRefV1>) -> ProbeResult<Vec<(OperationId,Vec<u8>)>> {
    let indexed = client.get_bounded(
        &ns.immutable_manifest_key(head.index_id), MAX_PACK_V2_INDEX_BYTES as u64,
    ).await.map_err(|e| format!("V2 pack index read: {e:?}"))?;
    require(indexed.blake3 == head.index_blake3, "V2 root/index BLAKE3 mismatch")?;
    let index = S3PackIndexRootV2::decode(ns, head.index_id, &indexed.bytes)
        .map_err(|e| format!("index rejected: {e:?}"))?;
    let mut shard_bytes = Vec::new();
    for r in &index.shards {
        let b = client.get_bounded(
            &ns.immutable_manifest_key(r.shard_id),
            MAX_PACK_V2_SHARD_BYTES as u64,
        ).await.map_err(|e| format!("V2 shard fetch: {e:?}"))?;
        require(b.blake3 == r.shard_blake3, "V2 shard BLAKE3 mismatch")?;
        shard_bytes.push((r.shard_id, b.bytes));
    }
    index.verify_complete(
        ns, head, manifest,
        &current_refs.values().cloned().collect::<Vec<_>>(),
        &shard_bytes,
    ).map_err(|e| format!("invalid V2 complete coverage: {e:?}"))?;
    Ok(shard_bytes)
}

async fn read_fixture_packs(client: &AwsS3ProbeClient, ns: &S3Keyspace, manifest: &S3ManifestV1, current_refs: &BTreeMap<RevisionId,S3RevisionRefV1>, shard_bytes: Vec<(OperationId,Vec<u8>)>) -> ProbeResult<RevisionDag> {
    let mut dag = RevisionDag::new();
    let mut seen = BTreeSet::new();
    for (id, bytes) in shard_bytes {
        let shard = S3PackIndexShardV2::decode(ns, id, &bytes)
            .map_err(|e| format!("invalid V2 shard: {e:?}"))?;
        for desc in shard.packs {
            let key = ns.immutable_blob_key(&desc.pack_blake3)
                .map_err(|e| format!("invalid pack key: {e:?}"))?;
            let packet = client.get_bounded(&key, MAX_PACK_V2_BYTES as u64)
                .await.map_err(|e| format!("pack payload read: {e:?}"))?;
            require(packet.blake3 == desc.pack_blake3,
                "packed S3 object BLAKE3 mismatch")?;
            verify_pack_members(&packet.bytes, &desc, &mut dag, &mut seen)?;
        }
    }
    require(seen.len() == manifest.total_revisions as usize
        && dag.active_len() == seen.len() && dag.pending_len() == 0
        && seen == current_refs.keys().copied().collect::<BTreeSet<_>>(),
        "incomplete packed DAG or unresolved parents")?;
    Ok(dag)
}
