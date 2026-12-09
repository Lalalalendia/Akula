//! Immutable manifest verification and journaled CAS phases.
use super::*;

impl AwsS3ProbeClient {
    pub(super) async fn read_manifest_shard(&self, shard_ref: &crate::sync::S3ManifestShardRefV1) -> Result<S3ManifestShardV1, S3HeadError> {
        let ns = &self.keyspace;
        let skey = ns.immutable_manifest_key(shard_ref.shard_id);
        let shard_data = self.get_bounded(&skey, MAX_SHARD_BYTES as u64).await?;
        if shard_data.blake3 != shard_ref.shard_blake3 {
            return Err(S3HeadError::IntegrityMismatch);
        }
        let shard = S3ManifestShardV1::decode(
            ns, shard_ref.shard_id, &shard_data.bytes,
        )?;
        if shard.revisions.len() != shard_ref.count as usize
            || shard.revisions.first().map(|r| r.revision_id) != Some(shard_ref.first_revision)
            || shard.revisions.last().map(|r| r.revision_id) != Some(shard_ref.last_revision)
        {
            return Err(S3HeadError::InvalidManifest);
        }

        Ok(shard)
    }

    pub(super) async fn accept_manifest_shard_revisions(&self, shard: S3ManifestShardV1, unique_revisions: &mut BTreeSet<crate::sync::RevisionId>, dag: &mut RevisionDag, unique_blobs: &mut BTreeMap<String,u64>, total: &mut usize) -> Result<(), S3HeadError> {
        // JoinSet aborts remaining read-only tasks on any early return.
        // Never queue more than 16 revision JSON requests at once.
        let mut tasks = tokio::task::JoinSet::new();
        for reference in shard.revisions {
            if !unique_revisions.insert(reference.revision_id) {
                return Err(S3HeadError::InvalidRevision);
            }
            let worker = self.clone();
            tasks.spawn(async move { worker.fetch_verified_revision(reference).await });
            if tasks.len() >= MAX_PARALLEL_REVISION_READS {
                let (reference, record) = tasks.join_next().await
                    .ok_or(S3HeadError::InvalidManifest)?
                    .map_err(|_| S3HeadError::InvalidRevision)??;
                accept_verified_revision(
                    dag, unique_blobs, total, reference, record,
                )?;
            }
        }
        while let Some(completed) = tasks.join_next().await {
            let (reference, record) = completed
                .map_err(|_| S3HeadError::InvalidRevision)??;
            accept_verified_revision(
                dag, unique_blobs, total, reference, record,
            )?;
        }
        Ok(())
    }

    pub(super) async fn verify_manifest_blob_streams(&self, unique_blobs: BTreeMap<String,u64>) -> Result<(), S3HeadError> {
        // Verify distinct content-addressed blobs only after DAG closure.
        // At most four whole-object streaming digests are active concurrently.
        // Every worker performs HEAD/GET If-Match/HEAD + BLAKE3, not ETag trust.
        let mut streams = tokio::task::JoinSet::new();
        for (hash, len) in unique_blobs {
            let worker = self.clone();
            streams.spawn(async move {
                let bkey = worker.keyspace.immutable_blob_key(&hash)
                    .map_err(|_| S3HeadError::InvalidRevision)?;
                let verified = worker.digest_stream_bounded(&bkey, len).await?;
                if verified.blake3 != hash || verified.object.byte_length != len {
                    return Err(S3HeadError::IntegrityMismatch);
                }
                Ok::<(), S3HeadError>(())
            });
            if streams.len() >= MAX_PARALLEL_BLOB_STREAMS {
                streams.join_next().await
                    .ok_or(S3HeadError::InvalidManifest)?
                    .map_err(|_| S3HeadError::InvalidManifest)??;
            }
        }
        while let Some(completed) = streams.join_next().await {
            completed.map_err(|_| S3HeadError::InvalidManifest)??;
        }
        Ok(())
    }

    pub(super) async fn verify_proposed_head_ancestry(&self, proposed: &S3HeadPointerV1, manifest: &S3ManifestV1, previous: Option<&S3VerifiedHead>) -> Result<(), S3HeadError> {
        if manifest.generation != proposed.generation()
            || manifest.previous_manifest_id != proposed.previous_manifest_id()
        { return Err(S3HeadError::InvalidManifest); }

        match previous {
            None if proposed.generation() == 1 && manifest.previous_manifest_id.is_none() => {}
            Some(parent)
                if proposed.is_direct_successor_of(&parent.pointer)
                    && manifest.is_successor_of(
                        &parent.manifest, parent.pointer.manifest_blake3(),
                    ) => {}
            _ => return Err(S3HeadError::InvalidManifest),
        }
        if let Some(parent) = previous {
            self.ensure_ancestor_revisions_retained(&parent.manifest, manifest).await?;
        }
        Ok(())
    }

    pub(super) async fn put_proposed_head(&self, key: &str, payload: &[u8], guard: S3PutCondition) -> Result<(), S3HeadError> {
        // Strict provider-enforced create/CAS. A 412 / lost ACK does not
        // authorize an overwrite or a second writer attempt.
        let put = self.put_conditionally(key, payload, guard).await;
        match put {
            Ok(_) | Err(S3TransportError::PreconditionFailed)
            | Err(S3TransportError::CommitUncertain) => {}
            Err(error) => return Err(error.into()),
        }

        Ok(())
    }

    pub(super) async fn confirm_proposed_head(&self, journal: &mut S3HeadJournal, operation_id: OperationId, proposed: &S3HeadPointerV1) -> Result<S3HeadPublication, S3HeadError> {
        // A concurrent client may have won. Only byte-exact current root and
        // a proven referenced manifest allow marking the SQLite attempt.
        let current = self.read_verified_head().await?;
        if let Some(verified) = current {
            if &verified.pointer == proposed {
                journal.mark_published(operation_id, &verified.etag)?;
                return Ok(S3HeadPublication::Published);
            }
            return Err(S3HeadError::Conflict);
        }
        Err(S3HeadError::RecoveryRequired)
    }
}
