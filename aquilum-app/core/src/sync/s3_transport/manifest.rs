//! SYNC-05d1: verified immutable S3 manifest graph and journaled root CAS.
//!
//! The sole mutable remote key is refs/current.json. Publication never deletes
//! remote data, mutates a user vault, acknowledges a document baseline or
//! automatically merges concurrent document edits. Conflict retains both
//! immutable proposals for a later explicit DAG reconciliation (05d2/05e).

mod journal;
mod verification_steps;
pub use journal::S3HeadJournal;

use super::{AwsS3ProbeClient, S3PutCondition, S3TransportError};
use crate::sync::{
    DagError, OperationId, RevisionDag, RevisionOperation, RevisionRecord,
    S3HeadPointerV1, S3ManifestError, S3ManifestShardV1, S3ManifestV1,
    S3RevisionRefV1, VaultId, MAX_MANIFEST_BYTES, MAX_SHARD_BYTES, MAX_REVISIONS,
};
use std::collections::{BTreeMap, BTreeSet};

const MAX_REVISION_JSON_BYTES: u64 = 64 * 1024;
const MAX_ANCESTOR_HOPS: usize = 1_024;
// Never issue an unbounded request fan-out for an attacker-controlled DAG.
// Metadata is capped at 16 * 64 KiB in-flight; content streams are separately
// capped at four concurrent reads, regardless of manifest revision count.
const MAX_PARALLEL_REVISION_READS: usize = 16;
const MAX_PARALLEL_BLOB_STREAMS: usize = 4;

#[derive(Debug)]
pub enum S3HeadError {
    Manifest(S3ManifestError),
    Transport(S3TransportError),
    Sqlite(rusqlite::Error),
    Dag(DagError),
    InvalidRevision,
    InvalidManifest,
    IntegrityMismatch,
    ConflictingOperation,
    Conflict,
    RecoveryRequired,
    TooManyAncestors,
    InvalidCursor,
    /// Preparing the in-memory revision snapshot would exceed its strict cap.
    SnapshotBudgetExceeded,
}

impl From<S3ManifestError> for S3HeadError {
    fn from(error: S3ManifestError) -> Self { Self::Manifest(error) }
}
impl From<S3TransportError> for S3HeadError {
    fn from(error: S3TransportError) -> Self { Self::Transport(error) }
}
impl From<rusqlite::Error> for S3HeadError {
    fn from(error: rusqlite::Error) -> Self { Self::Sqlite(error) }
}
impl From<DagError> for S3HeadError {
    fn from(error: DagError) -> Self { Self::Dag(error) }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct S3VerifiedHead {
    pub pointer: S3HeadPointerV1,
    /// Opaque S3 revision validator, never a BLAKE3 digest.
    pub etag: String,
    /// The strict, fully validated index of referenced revisions.
    pub manifest: S3ManifestV1,
}

/// A verified, manifest-pinned read-only index. It is NOT the RemoteStore
/// adapter: file writes, deletes, and provider mutations are unavailable.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct S3PinnedRevisionSnapshot {
    pub snapshot_id: String,
    revisions: Vec<S3RevisionRefV1>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct S3PinnedRevisionPage {
    pub snapshot_id: String,
    pub revisions: Vec<S3RevisionRefV1>,
    pub next_cursor: Option<String>,
    pub complete: bool,
}

impl S3PinnedRevisionSnapshot {
    pub fn len(&self) -> usize { self.revisions.len() }
    pub fn is_empty(&self) -> bool { self.revisions.is_empty() }

    /// Exact refs from a fully pinned V1 remote snapshot. Only the V2
    /// read-only sidecar verifier may reuse them; not a File Gate receipt.
    pub(crate) fn references_for_coord_v2(&self) -> &[S3RevisionRefV1] {
        &self.revisions
    }

    /// Index-based paging is meaningful only for this exact *immutable*,
    /// cryptographically checked snapshot. A cursor from another generation,
    /// a repeated/empty cursor or a page over 1000 items is rejected.
    pub fn page(&self, cursor: Option<&str>, limit: usize)
        -> Result<S3PinnedRevisionPage, S3HeadError>
    {
        if !(1..=1000).contains(&limit) {
            return Err(S3HeadError::InvalidCursor);
        }
        let start = if let Some(cursor) = cursor {
            let prefix = format!("{}:", self.snapshot_id);
            let index = cursor.strip_prefix(&prefix)
                .filter(|v| !v.is_empty() && !v.starts_with('0'))
                .and_then(|v| v.parse::<usize>().ok())
                .ok_or(S3HeadError::InvalidCursor)?;
            if index == 0 || index >= self.revisions.len() {
                return Err(S3HeadError::InvalidCursor);
            }
            index
        } else { 0 };
        let end = start.saturating_add(limit).min(self.revisions.len());
        Ok(S3PinnedRevisionPage {
            snapshot_id: self.snapshot_id.clone(),
            revisions: self.revisions[start..end].to_vec(),
            next_cursor: if end < self.revisions.len() {
                Some(format!("{}:{end}", self.snapshot_id))
            } else { None },
            complete: end == self.revisions.len(),
        })
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum S3HeadPublication {
    Published,
    Recovered,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum S3HeadAttemptPhase {
    Prepared,
    Published,
}

// A test-only stand-in for the verified pinning API. Production builds can
// obtain this type only through the existing complete S3 snapshot pipeline.
#[cfg(test)]
impl S3PinnedRevisionSnapshot {
    pub(crate) fn for_remote_anchor_test(snapshot_id: String, count: usize) -> Self {
        assert_eq!(count, 0, "only empty verified-DAG test fixtures are supported");
        Self { snapshot_id, revisions: Vec::new() }
    }

    /// Synthetic test fixture only: production snapshots are built by the
    /// canonical full remote verifier, never by untrusted metadata slices.
    pub(crate) fn for_coord_v2_test(
        snapshot_id: String, revisions: Vec<S3RevisionRefV1>,
    ) -> Self {
        Self { snapshot_id, revisions }
    }
}

/// Validate every revision identity and retain immutable blob candidates.
/// Completion order can differ from manifest order: RevisionDag.ingest
/// explicitly holds children until all their parents are present.
fn accept_verified_revision(
    dag: &mut RevisionDag,
    unique_blobs: &mut BTreeMap<String, u64>,
    total: &mut usize,
    reference: S3RevisionRefV1,
    revision: RevisionRecord,
) -> Result<(), S3HeadError> {
    if revision.id != reference.revision_id
        || revision.document_id != reference.document_id
    {
        return Err(S3HeadError::InvalidRevision);
    }
    match &revision.operation {
        RevisionOperation::Tombstone { .. } if reference.blob_bytes.is_none() => {}
        RevisionOperation::Content { blob_hash, .. }
        | RevisionOperation::Rename { blob_hash, .. } => {
            let len = reference.blob_bytes.ok_or(S3HeadError::InvalidRevision)?;
            if let Some(previous) = unique_blobs.insert(blob_hash.clone(), len) {
                if previous != len {
                    return Err(S3HeadError::InvalidRevision);
                }
            }
        }
        _ => return Err(S3HeadError::InvalidRevision),
    }
    dag.ingest(revision)?;
    *total = total.checked_add(1).ok_or(S3HeadError::InvalidManifest)?;
    if *total > MAX_REVISIONS {
        return Err(S3HeadError::InvalidManifest);
    }
    Ok(())
}

/// Proof by immutable revision-reference inclusion. Every predecessor entry
/// (including tombstones and both sides of a conflict) must still appear in
/// the successor with precisely the same document ID, BLAKE3 JSON digest and
/// blob size. This check alone does NOT verify content bytes; it is valid only
/// after the current manifest's full DAG/blob readback has already succeeded.
fn assert_revision_refs_retained(
    parent: &BTreeMap<crate::sync::RevisionId, S3RevisionRefV1>,
    child: &BTreeMap<crate::sync::RevisionId, S3RevisionRefV1>,
) -> Result<(), S3HeadError> {
    if !parent.iter().all(|(id, original)| child.get(id) == Some(original)) {
        return Err(S3HeadError::InvalidManifest);
    }
    Ok(())
}

impl AwsS3ProbeClient {
    async fn fetch_verified_revision(
        &self, reference: S3RevisionRefV1,
    ) -> Result<(S3RevisionRefV1, RevisionRecord), S3HeadError> {
        let key = self.keyspace.immutable_revision_key(reference.revision_id);
        let observed = self.get_bounded(&key, MAX_REVISION_JSON_BYTES).await?;
        if observed.blake3 != reference.revision_blake3 {
            return Err(S3HeadError::IntegrityMismatch);
        }
        let record: RevisionRecord = serde_json::from_slice(&observed.bytes)
            .map_err(|_| S3HeadError::InvalidRevision)?;
        if record.id != reference.revision_id
            || record.document_id != reference.document_id
        {
            return Err(S3HeadError::InvalidRevision);
        }
        Ok((reference, record))
    }

    /// Retrieve a BLAKE3-pinned immutable manifest and verify every shard,
    /// per-document revision DAG and referenced blob, with strict I/O bounds.
    /// Independent S3 objects may be checked concurrently, but any missing,
    /// malformed or stale object fails the entire manifest verification.
    /// No ListObjectsV2 discovery, local filesystem access, or baseline write.
    pub async fn read_verified_manifest(
        &self,
        manifest_id: OperationId,
        expected_hash: &str,
    ) -> Result<S3ManifestV1, S3HeadError> {
        let ns = &self.keyspace;
        let key = ns.immutable_manifest_key(manifest_id);
        let payload = self.get_bounded(&key, MAX_MANIFEST_BYTES as u64).await?;
        if payload.blake3 != expected_hash {
            return Err(S3HeadError::IntegrityMismatch);
        }
        let manifest = S3ManifestV1::decode(ns, manifest_id, &payload.bytes)?;
        let mut dag = RevisionDag::new();
        let mut unique_blobs = BTreeMap::new();
        let mut unique_revisions = BTreeSet::new();
        let mut total = 0_usize;

        for shard_ref in &manifest.shards {
            let shard = self.read_manifest_shard(shard_ref).await?;

            self.accept_manifest_shard_revisions(shard, &mut unique_revisions, &mut dag, &mut unique_blobs, &mut total).await?;
        }

        if total != manifest.total_revisions as usize || dag.pending_len() != 0
            || dag.active_len() != total
        {
            return Err(S3HeadError::InvalidManifest);
        }

        self.verify_manifest_blob_streams(unique_blobs).await?;
        Ok(manifest)
    }

    /// Construct an exact revision identity map pinned to immutable shard
    /// digests. A successor MUST preserve every previously referenced DAG
    /// revision (including tombstones and both sides of a conflict). A lone
    /// correct-looking parent hash does not prevent destructive omission.
    async fn revision_index(
        &self, manifest: &S3ManifestV1,
    ) -> Result<BTreeMap<crate::sync::RevisionId, S3RevisionRefV1>, S3HeadError> {
        let mut result = BTreeMap::new();
        for reference in &manifest.shards {
            let bytes = self.get_bounded(
                &self.keyspace.immutable_manifest_key(reference.shard_id),
                MAX_SHARD_BYTES as u64,
            ).await?;
            if bytes.blake3 != reference.shard_blake3 {
                return Err(S3HeadError::IntegrityMismatch);
            }
            let shard = S3ManifestShardV1::decode(
                &self.keyspace, reference.shard_id, &bytes.bytes,
            )?;
            if shard.revisions.len() != reference.count as usize
                || shard.revisions.first().map(|r| r.revision_id) != Some(reference.first_revision)
                || shard.revisions.last().map(|r| r.revision_id) != Some(reference.last_revision)
            { return Err(S3HeadError::InvalidManifest); }
            for revision in shard.revisions {
                if result.insert(revision.revision_id, revision).is_some() {
                    return Err(S3HeadError::InvalidRevision);
                }
            }
        }
        if result.len() != manifest.total_revisions as usize {
            return Err(S3HeadError::InvalidManifest);
        }
        Ok(result)
    }

    async fn ensure_ancestor_revisions_retained(
        &self, parent: &S3ManifestV1, child: &S3ManifestV1,
    ) -> Result<(), S3HeadError> {
        let old = self.revision_index(parent).await?;
        let new = self.revision_index(child).await?;
        assert_revision_refs_retained(&old, &new)
    }

    /// Root read is protected by HEAD/GET If-Match/HEAD; referent's exact
    /// immutable bytes and every listed DAG dependency are checked, too.
    pub async fn read_verified_head(&self)
        -> Result<Option<S3VerifiedHead>, S3HeadError>
    {
        let root_key = self.keyspace.current_head_key();
        let current = match self.get_bounded(&root_key, 4096).await {
            Ok(value) => value,
            Err(S3TransportError::NotFound) => return Ok(None),
            Err(err) => return Err(err.into()),
        };
        let pointer = S3HeadPointerV1::decode(&current.bytes, &self.keyspace)
            .map_err(|_| S3HeadError::InvalidManifest)?;
        let manifest = self.read_verified_manifest(
            pointer.manifest_id(), pointer.manifest_blake3(),
        ).await?;
        if manifest.generation != pointer.generation()
            || manifest.previous_manifest_id != pointer.previous_manifest_id()
        { return Err(S3HeadError::InvalidManifest); }

        // Verify the direct immutable ancestry: no fabricated parent link.
        // A bounded full history traversal is used by the publication path.
        if manifest.generation > 1 {
            let (Some(parent_id), Some(parent_hash)) = (
                manifest.previous_manifest_id, manifest.previous_manifest_blake3.as_deref()
            ) else { return Err(S3HeadError::InvalidManifest); };
            // The CURRENT manifest already passed full JSON/DAG/blob readback.
            // Re-fetch the immutable predecessor envelope by its pinned BLAKE3,
            // then verify the exact reference inclusion through strict shard
            // digests. Re-hashing all predecessor blobs would only repeat the
            // same proof and makes N generations increasingly expensive.
            let previous = self.read_manifest_envelope(parent_id, parent_hash).await?;
            if !manifest.is_successor_of(&previous, parent_hash) {
                return Err(S3HeadError::InvalidManifest);
            }
            self.ensure_ancestor_revisions_retained(&previous, &manifest).await?;
        }
        Ok(Some(S3VerifiedHead {
            pointer, etag: current.object.etag, manifest,
        }))
    }

    async fn read_manifest_envelope(
        &self, id: OperationId, digest: &str,
    ) -> Result<S3ManifestV1, S3HeadError> {
        let data = self.get_bounded(
            &self.keyspace.immutable_manifest_key(id), MAX_MANIFEST_BYTES as u64,
        ).await?;
        if data.blake3 != digest { return Err(S3HeadError::IntegrityMismatch); }
        Ok(S3ManifestV1::decode(&self.keyspace, id, &data.bytes)?)
    }

    /// Verify a complete predecessor chain of *immutable manifests* (not raw
    /// S3 listings). Hitting max_hops produces Hold, never a false empty vault.
    pub async fn verify_manifest_ancestors(
        &self, head: &S3VerifiedHead, max_hops: usize,
    ) -> Result<usize, S3HeadError> {
        if max_hops == 0 || max_hops > MAX_ANCESTOR_HOPS {
            return Err(S3HeadError::TooManyAncestors);
        }
        let mut cursor = head.manifest.clone();
        // Anchor the caller's pinned manifest to immutable cloud bytes even
        // when this method is invoked directly with a constructed value.
        let cursor_digest = cursor.digest(&self.keyspace)?;
        let root = self.read_manifest_envelope(cursor.manifest_id, &cursor_digest).await?;
        if root != cursor {
            return Err(S3HeadError::InvalidManifest);
        }
        let mut cursor_refs = self.revision_index(&cursor).await?;
        let mut visited = BTreeSet::new();
        let mut hops = 0;
        while let (Some(id), Some(hash)) = (
            cursor.previous_manifest_id, cursor.previous_manifest_blake3.as_deref(),
        ) {
            if hops == max_hops || !visited.insert(id) {
                return Err(S3HeadError::TooManyAncestors);
            }
            // Authenticate the immutable manifest *envelope* and each shard,
            // not every previous content blob. The current complete snapshot
            // was verified upstream and all predecessor refs must survive
            // unchanged into it. Reuse the child index for the next edge,
            // fetching each ancestral index only once.
            let parent = self.read_manifest_envelope(id, hash).await?;
            if !cursor.is_successor_of(&parent, hash) {
                return Err(S3HeadError::InvalidManifest);
            }
            let parent_refs = self.revision_index(&parent).await?;
            assert_revision_refs_retained(&parent_refs, &cursor_refs)?;
            cursor = parent;
            cursor_refs = parent_refs;
            hops += 1;
        }
        Ok(hops)
    }

    /// Build a stable revision index ONLY after HEAD, manifest, every shard,
    /// every revision DAG edge and all referenced blobs have been verified.
    /// A later CAS changes the current head, not these immutable pages.
    pub async fn pin_revision_snapshot(&self)
        -> Result<Option<S3PinnedRevisionSnapshot>, S3HeadError>
    {
        let Some(head) = self.read_verified_head().await? else { return Ok(None); };
        self.verify_manifest_ancestors(&head, MAX_ANCESTOR_HOPS).await?;
        let refs = self.revision_index(&head.manifest).await?;
        Ok(Some(S3PinnedRevisionSnapshot {
            snapshot_id: format!("{}:{}", head.manifest.manifest_id,
                head.pointer.manifest_blake3()),
            revisions: refs.into_values().collect(),
        }))
    }

    /// Pin one historical V1 immutable manifest independently by its
    /// externally BLAKE3-linked identity. Used only by bounded read-only
    /// offline-chain verification after the durable scoped anchor walker has
    /// checked every predecessor and the stable mutable S3 head.
    ///
    /// This is deliberately the FULL conservative pin: every shard, JSON,
    /// blob and DAG is rechecked before a derived snapshot is usable. It is
    /// expensive and has no File Gate or confirmed-baseline authority.
    pub(super) async fn pin_historical_manifest_snapshot(
        &self,
        manifest_id: OperationId,
        digest: &str,
    ) -> Result<(S3ManifestV1, S3PinnedRevisionSnapshot), S3HeadError> {
        let manifest = self.read_verified_manifest(manifest_id, digest).await?;
        let refs = self.revision_index(&manifest).await?;
        let pin = S3PinnedRevisionSnapshot {
            snapshot_id: format!("{}:{}", manifest_id, digest),
            revisions: refs.into_values().collect(),
        };
        Ok((manifest, pin))
    }

    /// Unknown/inaccessible roots are errors, NEVER an empty page. The caller
    /// may discard a pinned snapshot when false, but cannot use this alone as
    /// deletion authority.
    pub async fn is_snapshot_current(&self, snapshot: &S3PinnedRevisionSnapshot)
        -> Result<bool, S3HeadError>
    {
        let now = self.read_verified_head().await?;
        Ok(now.is_some_and(|head| {
            snapshot.snapshot_id == format!("{}:{}", head.manifest.manifest_id,
                head.pointer.manifest_blake3())
        }))
    }

    /// Only small manifest bodies. This is an immutable, guarded publish:
    /// when a server response is lost, full readback decides, not a blind retry.
    pub async fn store_manifest_object(
        &self, id: OperationId, bytes: &[u8],
    ) -> Result<String, S3HeadError> {
        if bytes.len() > MAX_MANIFEST_BYTES {
            return Err(S3HeadError::Manifest(S3ManifestError::Oversized));
        }
        let key = self.keyspace.immutable_manifest_key(id);
        // Every immutable manifest/shard has the same strict name policy.
        let write = self.put_conditionally(&key, bytes, S3PutCondition::IfAbsent).await;
        match write {
            Ok(_) | Err(S3TransportError::PreconditionFailed)
            | Err(S3TransportError::CommitUncertain) => {}
            Err(error) => return Err(error.into()),
        }
        let observed = self.get_bounded(&key, MAX_MANIFEST_BYTES as u64).await?;
        let digest = blake3::hash(bytes).to_hex().to_string();
        if observed.blake3 != digest || observed.bytes != bytes {
            return Err(S3HeadError::IntegrityMismatch);
        }
        Ok(digest)
    }

    /// The caller MUST provide a verified old head (or None for bootstrap).
    /// A never-before-seen operation is persisted BEFORE any mutable S3 PUT.
    /// An uncertain old attempt is only read back; NEVER blindly retried.
    pub async fn publish_head_cas(
        &self,
        journal: &mut S3HeadJournal,
        operation_id: OperationId,
        proposed: S3HeadPointerV1,
        previous: Option<&S3VerifiedHead>,
    ) -> Result<S3HeadPublication, S3HeadError> {
        if operation_id != proposed.manifest_id() {
            return Err(S3HeadError::ConflictingOperation);
        }
        let manifest = self.read_verified_manifest(
            proposed.manifest_id(), proposed.manifest_blake3(),
        ).await?;
        self.verify_proposed_head_ancestry(&proposed, &manifest, previous).await?;
        let expected_etag = previous.map(|head| head.etag.as_str());
        let key = self.keyspace.current_head_key();
        let payload = proposed.encode(&self.keyspace)
            .map_err(|_| S3HeadError::InvalidManifest)?;
        let fresh = journal.begin(operation_id, self.keyspace.vault_id(), &key,
            expected_etag, &payload)?;

        let now = self.read_verified_head().await?;
        if now.as_ref().is_some_and(|head| head.pointer == proposed) {
            journal.mark_published(operation_id, &now.unwrap().etag)?;
            return Ok(S3HeadPublication::Recovered);
        }
        if !fresh {
            // Lost ACK, changed head, or unresolved prior network action:
            // no replay even if current still equals the old baseline.
            return Err(S3HeadError::RecoveryRequired);
        }
        let guard = match (previous, now.as_ref()) {
            (None, None) => S3PutCondition::IfAbsent,
            (Some(old), Some(current))
                if old.etag == current.etag && old.pointer == current.pointer =>
                    S3PutCondition::IfMatch(old.etag.clone()),
            _ => return Err(S3HeadError::Conflict),
        };

        self.put_proposed_head(&key, &payload, guard).await?;

        self.confirm_proposed_head(journal, operation_id, &proposed).await
    }
}

#[cfg(test)]
mod tests {
    include!("manifest/manifest_tests.rs");
}
