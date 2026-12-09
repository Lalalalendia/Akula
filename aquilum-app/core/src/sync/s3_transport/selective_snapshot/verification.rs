//! Selective V1 snapshot admission and verification; never grants apply authority.
use super::*;
use crate::sync::{S3RemoteAnchor, VaultId};

impl AwsS3ProbeClient {
    pub(super) fn validate_selective_anchor(&self, scope: &S3RemoteAnchorScope, journal: &S3RemoteAnchorJournal, previously_pinned: &S3VerifiedRevisionMetadataStore, max_metadata_bytes: usize) -> Result<S3RemoteAnchor, S3SelectiveReadError> {
        // No network access until actual SDK transport matches scope and the
        // cache is demonstrably from the previously persisted S3 root.
        if !scope.matches_connection(self.bound_profile(), self.bound_keyspace()) {
            return Err(S3SelectiveReadError::CacheDoesNotMatchDurableAnchor);
        }
        let anchor = journal.load(scope)?
            .ok_or(S3SelectiveReadError::CacheDoesNotMatchDurableAnchor)?;
        if !previously_pinned.is_verified_for(
            self.keyspace.vault_id(), &snapshot_id(anchor.pointer()),
        ) {
            return Err(S3SelectiveReadError::CacheDoesNotMatchDurableAnchor);
        }
        if max_metadata_bytes == 0
            || max_metadata_bytes > MAX_S3_REVISION_METADATA_CACHE_BYTES
            || previously_pinned.total_bytes() > max_metadata_bytes
        {
            return Err(S3SelectiveReadError::Head(S3HeadError::SnapshotBudgetExceeded));
        }
        Ok(anchor)
    }

    pub(super) async fn read_selective_manifest(&self, remote: &S3HeadPointerV1, old_head: &S3HeadPointerV1, generations: usize, frames: &[Vec<u8>]) -> Result<S3ManifestV1, S3SelectiveReadError> {
        // The walker already checked stable root and exact parent chain.
        // Pin the latest immutable root again and recheck it against the
        // walker's head; the final root read after selective I/O catches races.
        let raw = self.get_bounded(
            &self.keyspace.immutable_manifest_key(remote.manifest_id()),
            MAX_MANIFEST_BYTES as u64,
        ).await?;
        if raw.blake3 != remote.manifest_blake3() {
            return Err(S3SelectiveReadError::Head(S3HeadError::IntegrityMismatch));
        }
        let manifest = S3ManifestV1::decode(
            &self.keyspace, remote.manifest_id(), &raw.bytes,
        ).map_err(S3HeadError::from)?;
        if manifest.generation != remote.generation()
            || (generations == 1
                && (manifest.previous_manifest_id != Some(old_head.manifest_id())
                    || manifest.previous_manifest_blake3.as_deref()
                        != Some(old_head.manifest_blake3())))
            || (generations > 1
                && frames.first().map(|f| f.as_slice())
                    != Some(raw.bytes.as_slice()))
        {
            return Err(S3SelectiveReadError::Head(S3HeadError::InvalidManifest));
        }
        Ok(manifest)
    }

    pub(super) async fn recheck_selective_snapshot_head(&self, remote: &S3HeadPointerV1, expected_etag: &str) -> Result<(), S3SelectiveReadError> {
        let after = self.get_bounded(&self.keyspace.current_head_key(), 4096).await?;
        let current = S3HeadPointerV1::decode(&after.bytes, &self.keyspace)
            .map_err(|_| S3SelectiveReadError::Head(S3HeadError::InvalidManifest))?;
        if current != *remote || after.object.etag != expected_etag {
            return Err(S3SelectiveReadError::HeadChangedDuringVerification);
        }
        Ok(())
    }
}

pub(super) struct SelectiveProgress {
    known_blobs: BTreeMap<String, u64>,
    next: S3VerifiedRevisionMetadataStore,
    seen: BTreeSet<RevisionId>,
    reused_shards: usize,
    checked_new_shards: usize,
    reused_revisions: usize,
    fetched_revisions: usize,
    checked_blobs: usize,
    new_revision_ids: Vec<RevisionId>,
}

impl SelectiveProgress {
    pub(super) fn new(previously_pinned: &S3VerifiedRevisionMetadataStore, vault: VaultId, remote_id: String, max_metadata_bytes: usize) -> Result<Self, S3SelectiveReadError> {
        // Reuse only the prior full-pin cache, without granting apply authority.
        let known_blobs = old_blobs(previously_pinned)?;
        let next = S3VerifiedRevisionMetadataStore::new(vault, remote_id, max_metadata_bytes)?;
        Ok(Self {
            known_blobs, next, seen: BTreeSet::new(),
            reused_shards: 0, checked_new_shards: 0, reused_revisions: 0,
            fetched_revisions: 0, checked_blobs: 0, new_revision_ids: Vec::new(),
        })
    }

    pub(super) fn reuse_shard(&mut self, previously_pinned: &S3VerifiedRevisionMetadataStore, shard_ref: &S3ManifestShardRefV1) -> Result<(), S3SelectiveReadError> {
        let entries: Vec<_> = previously_pinned.verified_entries()
            .filter(|(reference, _)| {
                reference.revision_id >= shard_ref.first_revision
                    && reference.revision_id <= shard_ref.last_revision
            })
            .collect();
        if entries.len() != shard_ref.count as usize
            || entries.first().map(|(r,_)|r.revision_id)
                != Some(shard_ref.first_revision)
            || entries.last().map(|(r,_)|r.revision_id)
                != Some(shard_ref.last_revision)
        {
            return Err(S3SelectiveReadError::Head(S3HeadError::InvalidManifest));
        }
        for (reference, json) in entries {
            self.next.accept(reference.clone(), json.to_vec())?;
            if !self.seen.insert(reference.revision_id) {
                return Err(S3SelectiveReadError::Head(S3HeadError::InvalidRevision));
            }
            self.reused_revisions += 1;
        }
        self.reused_shards += 1;
        Ok(())
    }

    pub(super) async fn read_changed_shard(&mut self, client: &AwsS3ProbeClient, previously_pinned: &S3VerifiedRevisionMetadataStore, shard_ref: &S3ManifestShardRefV1) -> Result<(), S3SelectiveReadError> {
        // Rebuilt shards can contain old revisions and tombstones.
        // Reuse old revision JSON only after matching its exact immutable
        // reference, not by file path, timestamp or blob size.
        self.checked_new_shards += 1;
        let payload = client.get_bounded(
            &client.keyspace.immutable_manifest_key(shard_ref.shard_id),
            MAX_SHARD_BYTES as u64,
        ).await?;
        if payload.blake3 != shard_ref.shard_blake3 {
            return Err(S3SelectiveReadError::Head(S3HeadError::IntegrityMismatch));
        }
        let shard = S3ManifestShardV1::decode(
            &client.keyspace, shard_ref.shard_id, &payload.bytes,
        ).map_err(S3HeadError::from)?;
        check_shard_ref(&shard, shard_ref)?;
        for reference in shard.revisions {
            if !self.seen.insert(reference.revision_id) {
                return Err(S3SelectiveReadError::Head(S3HeadError::InvalidRevision));
            }
            if let Some(cached) = cached_or_new(previously_pinned, &reference)? {
                self.next.accept(reference, cached)?;
                self.reused_revisions += 1;
                continue;
            }
            let raw = client.get_bounded(
                &client.keyspace.immutable_revision_key(reference.revision_id),
                MAX_REVISION_BYTES,
            ).await?;
            if raw.blake3 != reference.revision_blake3 {
                return Err(S3SelectiveReadError::Head(S3HeadError::IntegrityMismatch));
            }
            self.next.accept(reference.clone(), raw.bytes.clone())?;

            self.verify_new_blob(client, &reference, &raw.bytes).await?;
            self.new_revision_ids.push(reference.revision_id);
            self.fetched_revisions += 1;
        }
        Ok(())
    }

    async fn verify_new_blob(&mut self, client: &AwsS3ProbeClient, reference: &S3RevisionRefV1, json: &[u8]) -> Result<(), S3SelectiveReadError> {
        if let Some((hash, length)) = expected_blob(reference, json)? {
            if let Some(old) = self.known_blobs.get(&hash) {
                if *old != length {
                    return Err(S3SelectiveReadError::InconsistentContentLength);
                }
            } else {
                let key = client.keyspace.immutable_blob_key(&hash)
                    .map_err(|_| S3SelectiveReadError::Head(S3HeadError::InvalidRevision))?;
                let checked = client.digest_stream_bounded(&key, length).await?;
                if checked.blake3 != hash || checked.object.byte_length != length {
                    return Err(S3SelectiveReadError::Head(S3HeadError::IntegrityMismatch));
                }
                self.known_blobs.insert(hash, length);
                self.checked_blobs += 1;
            }
        }
        Ok(())
    }

    pub(super) fn validate_complete(&mut self, manifest: &S3ManifestV1, previously_pinned: &S3VerifiedRevisionMetadataStore) -> Result<(), S3SelectiveReadError> {
        if self.next.len() != manifest.total_revisions as usize
            || self.next.len() > MAX_REVISIONS
        {
            return Err(S3SelectiveReadError::Head(S3HeadError::InvalidManifest));
        }
        // Publication is append-only. Not just identical shard refs: every
        // old revision, tombstone and both offline sibling heads MUST survive
        // any changed/resharded representation, with exact immutable metadata.
        for (reference, _) in previously_pinned.verified_entries() {
            if !self.seen.contains(&reference.revision_id) {
                return Err(S3SelectiveReadError::MissingPreviouslyVerifiedRevision);
            }
        }
        self.next.validate_complete_dag()?;
        Ok(())
    }

    pub(super) fn into_preview(mut self, remote_id: String) -> S3SelectiveRevisionPreview {
        self.new_revision_ids.sort_unstable();
        S3SelectiveRevisionPreview {
            remote_snapshot_id: remote_id,
            total_revisions: self.next.len(),
            reused_shards: self.reused_shards,
            checked_new_shards: self.checked_new_shards,
            reused_revision_json: self.reused_revisions,
            downloaded_revision_json: self.fetched_revisions,
            newly_verified_blobs: self.checked_blobs,
            new_revision_ids: self.new_revision_ids,
            requires_full_apply_gate: true,
        }
    }
}
