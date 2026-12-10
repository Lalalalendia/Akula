//! SYNC-DELTA-01g: selective, read-only verification of newly referenced
//! immutable S3 revision metadata and new content blobs.
//!
//! This is an *advisory preview*, NOT a fully pinned new remote snapshot,
//! File Gate admission, remote publication, or confirmed document baseline.
//! Previously pinned objects are reused only by exact immutable hash/identity
//! under a previously verified, profile-bound SQLite S3 remote anchor.
//! Earlier blobs are NOT re-probed for their *current availability*: the user
//! vault must not be mutated based on this preview. Before enabling user sync,
//! provide a separately approved retention and protected apply contract.
//!
//! This narrow initial slice supports unchanged head and exactly ONE complete
//! successor generation; multiple missed generations require verified-history
//! fallback so an intermediate sibling/tombstone can never disappear unseen.
//! No S3 ListObjectsV2, PUT, DELETE, GC or local filesystem mutation.

mod verification;

use std::collections::{BTreeMap, BTreeSet};

use super::{
    AwsS3ProbeClient, S3HeadError, S3TransportError,
    S3VerifiedRevisionMetadataStore,
    MAX_S3_REVISION_METADATA_CACHE_BYTES,
};
use crate::sync::{
    RevisionId, RevisionOperation, RevisionRecord,
    S3AnchoredWalkError, S3ManifestDeltaBase, S3ManifestDeltaLimits,
    S3ManifestDeltaOutcome, S3ManifestShardRefV1, S3ManifestShardV1,
    S3ManifestV1, S3RemoteAnchorError, S3RemoteAnchorJournal,
    S3RemoteAnchorScope, S3HeadPointerV1, S3RevisionRefV1,
    MAX_MANIFEST_BYTES, MAX_SHARD_BYTES, MAX_REVISIONS,
    walk_s3_delta_from_saved_anchor,
};

const MAX_REVISION_BYTES: u64 = 64 * 1024;

/// A read-only count/provenance receipt; deliberately does NOT implement
/// RemoteStore or expose authority to plan local deletes, edits or baseline.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct S3SelectiveRevisionPreview {
    pub remote_snapshot_id: String,
    pub total_revisions: usize,
    pub reused_shards: usize,
    pub checked_new_shards: usize,
    pub reused_revision_json: usize,
    pub downloaded_revision_json: usize,
    pub newly_verified_blobs: usize,
    pub new_revision_ids: Vec<RevisionId>,
    /// Always true: this is a metadata-only advisory record, *not* evidence
    /// of the ongoing availability of already-verified immutable S3 blobs.
    pub requires_full_apply_gate: bool,
}

#[derive(Debug)]
pub enum S3SelectiveReadError {
    Anchor(S3RemoteAnchorError),
    Walk(S3AnchoredWalkError),
    Head(S3HeadError),
    Transport(S3TransportError),
    CacheDoesNotMatchDurableAnchor,
    /// No complete immutable S3/manifest retention evidence for an offline
    /// chain longer than one generation. Never silently ignore intermediate
    /// tombstone or concurrent offline sibling records.
    VerifiedFullHistoryRequired,
    ImmutableRevisionRewritten,
    ImmutableShardRewritten,
    MissingPreviouslyVerifiedRevision,
    InconsistentContentLength,
    HeadChangedDuringVerification,
}

impl From<S3RemoteAnchorError> for S3SelectiveReadError {
    fn from(v: S3RemoteAnchorError) -> Self { Self::Anchor(v) }
}
impl From<S3AnchoredWalkError> for S3SelectiveReadError {
    fn from(v: S3AnchoredWalkError) -> Self { Self::Walk(v) }
}
impl From<S3HeadError> for S3SelectiveReadError {
    fn from(v: S3HeadError) -> Self { Self::Head(v) }
}
impl From<S3TransportError> for S3SelectiveReadError {
    fn from(v: S3TransportError) -> Self { Self::Transport(v) }
}

fn snapshot_id(head: &S3HeadPointerV1) -> String {
    format!("{}:{}", head.manifest_id(), head.manifest_blake3())
}

fn expected_blob(
    reference: &S3RevisionRefV1,
    json: &[u8],
) -> Result<Option<(String, u64)>, S3SelectiveReadError> {
    let record: RevisionRecord = serde_json::from_slice(json)
        .map_err(|_| S3SelectiveReadError::Head(S3HeadError::InvalidRevision))?;
    match record.operation {
        RevisionOperation::Content { blob_hash, .. }
        | RevisionOperation::Rename { blob_hash, .. } => {
            let length = reference.blob_bytes
                .ok_or(S3SelectiveReadError::Head(S3HeadError::InvalidRevision))?;
            Ok(Some((blob_hash, length)))
        }
        RevisionOperation::Tombstone { .. } if reference.blob_bytes.is_none() => Ok(None),
        _ => Err(S3SelectiveReadError::Head(S3HeadError::InvalidRevision)),
    }
}

fn check_shard_ref(
    shard: &S3ManifestShardV1,
    reference: &S3ManifestShardRefV1,
) -> Result<(), S3SelectiveReadError> {
    if shard.revisions.len() != reference.count as usize
        || shard.revisions.first().map(|r| r.revision_id)
            != Some(reference.first_revision)
        || shard.revisions.last().map(|r| r.revision_id)
            != Some(reference.last_revision)
    {
        return Err(S3SelectiveReadError::Head(S3HeadError::InvalidManifest));
    }
    Ok(())
}

/// Compare an old verified cache with a canonical replacement shard and
/// reject any reuse of an immutable revision UUID with changed metadata.
fn cached_or_new(
    cache: &S3VerifiedRevisionMetadataStore,
    reference: &S3RevisionRefV1,
) -> Result<Option<Vec<u8>>, S3SelectiveReadError> {
    match cache.cached_revision(reference.revision_id) {
        Some((old, json)) if old == reference => Ok(Some(json.to_vec())),
        Some(_) => Err(S3SelectiveReadError::ImmutableRevisionRewritten),
        None => Ok(None),
    }
}

fn old_blobs(
    cache: &S3VerifiedRevisionMetadataStore,
) -> Result<BTreeMap<String, u64>, S3SelectiveReadError> {
    let mut blobs = BTreeMap::new();
    for (reference, json) in cache.verified_entries() {
        if let Some((hash, length)) = expected_blob(reference, json)? {
            if let Some(old) = blobs.insert(hash, length) {
                if old != length {
                    return Err(S3SelectiveReadError::InconsistentContentLength);
                }
            }
        }
    }
    Ok(blobs)
}

impl AwsS3ProbeClient {
    /// Read-only selective verification against an in-memory cache that was
    /// previously materialized by the existing FULL pinned S3 verifier.
    ///
    /// The cache's snapshot ID is checked against the DURABLE scope-bound
    /// SQLite anchor, not against any caller-supplied free-form checkpoint.
    /// We require one immediate successor generation, avoiding unverified
    /// intermediate history. Old verified JSON is reused by exact revision
    /// reference; new revision JSON and unique new blob bytes are checked by
    /// the canonical bounded transport. Entire resulting DAG and old-reference
    /// preservation are checked before returning any advisory preview.
    ///
    /// The caller MUST NOT turn this preview into deletion authority or a
    /// remote \`ConfirmedBaseline\`. Reuse does not prove old S3 objects are
    /// still reachable today, nor does it authenticate a remote writer.
    pub async fn inspect_selective_s3_revision_changes(
        &self,
        scope: &S3RemoteAnchorScope,
        journal: &S3RemoteAnchorJournal,
        previously_pinned: &S3VerifiedRevisionMetadataStore,
        max_metadata_bytes: usize,
        limits: S3ManifestDeltaLimits,
    ) -> Result<S3SelectiveRevisionPreview, S3SelectiveReadError> {
        let anchor = self.validate_selective_anchor(scope, journal, previously_pinned, max_metadata_bytes)?;

        let delta = walk_s3_delta_from_saved_anchor(self, scope, journal, limits).await?;
        let remote = delta.observed_head.pointer();
        let remote_id = snapshot_id(remote);
        let generations = match delta.outcome {
            S3ManifestDeltaOutcome::HeadUnchanged => {
                return Ok(S3SelectiveRevisionPreview {
                    remote_snapshot_id: remote_id,
                    total_revisions: previously_pinned.len(),
                    reused_shards: 0,
                    checked_new_shards: 0,
                    reused_revision_json: previously_pinned.len(),
                    downloaded_revision_json: 0,
                    newly_verified_blobs: 0,
                    new_revision_ids: Vec::new(),
                    requires_full_apply_gate: true,
                });
            }
            S3ManifestDeltaOutcome::Complete {
                generations_traversed,
                base: S3ManifestDeltaBase::VerifiedCheckpoint,
                ..
            } if generations_traversed >= 1 => generations_traversed,
            _ => return Err(S3SelectiveReadError::VerifiedFullHistoryRequired),
        };

        let manifest = self.read_selective_manifest(remote, anchor.pointer(), generations, &delta.verified_manifest_frames).await?;
        let prior = S3ManifestV1::decode(
            &self.keyspace, anchor.pointer().manifest_id(), anchor.manifest_bytes(),
        ).map_err(S3HeadError::from)?;
        if generations > 1 {
            // Prior full verification + exact BLAKE3-linked manifest frames
            // are insufficient on their own: a deleted intermediate sibling
            // or tombstone could be absent from the latest canonical root.
            // Fetch and verify each changed shard through EVERY generation,
            // refuse any disappearance or UUID rewrite, then proceed to the
            // existing final JSON/blob/DAG verifier. This remains advisory.
            super::offline_retention::verify_offline_retention(
                self, &self.keyspace, &prior, previously_pinned, remote,
                &delta.verified_manifest_frames, limits,
            ).await?;
        }
        let old_shards: BTreeMap<_,_> =
            prior.shards.iter().map(|r| (r.shard_id, r)).collect();

        let mut progress = verification::SelectiveProgress::new(previously_pinned, self.keyspace.vault_id(), remote_id.clone(), max_metadata_bytes)?;

        for shard_ref in &manifest.shards {
            let stable = old_shards.get(&shard_ref.shard_id)
                .is_some_and(|old| *old == shard_ref);
            if stable {
                progress.reuse_shard(previously_pinned, shard_ref)?;
                continue;
            }

            progress.read_changed_shard(self, previously_pinned, shard_ref).await?;
        }

        progress.validate_complete(&manifest, previously_pinned)?;

        self.recheck_selective_snapshot_head(remote, delta.observed_head.etag()).await?;

        Ok(progress.into_preview(remote_id))
    }
}

#[cfg(test)]
mod tests {
    include!("selective_snapshot/preview_tests.rs");
}


/// Explicitly invoked disposable-MinIO performance experiment. This test is
/// ignored in the standard suite and records observed SDK HEAD/GET attempts,
/// payload bytes and wall time for full pinning versus selective PREVIEW.
///
/// Important: a selective preview is NOT a fresh full-availability proof or
/// File Gate receipt. Speed ratios are discovery-only, not end-to-end sync.
/// Existing 10k S3 pagination tests are not a substitute for this workload.
#[cfg(test)]
mod selective_ab_benchmark {
    include!("selective_snapshot/benchmark_tests.rs");
}
