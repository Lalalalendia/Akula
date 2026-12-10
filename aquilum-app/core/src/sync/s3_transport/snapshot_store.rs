//! SYNC-05d2: bounded, verified *revision metadata* RemoteStore bridge.
//!
//! S3 is async; RemoteStore is sync. All network IO happens exactly once
//! during async construction on a dedicated Core worker. The resulting object
//! is a private immutable, memory-bounded view of revision JSON, NOT a file
//! mirror, blob transport, live cloud client, or deletion authority.
//!
//! A raw S3 ListObjectsV2 result must never be used as the snapshot source.

use super::{AwsS3ProbeClient, S3HeadError, S3TransportError};
use crate::sync::{
    ProviderCapabilities, RemoteObject, RemotePage,
    RemotePrecondition, RemoteStore, RemoteStoreError, RemoteWriteReceipt,
    RevisionDag, RevisionOperation, RevisionRecord, S3HeadPointerV1,
    S3RevisionRefV1, RevisionId, RevisionInventory, VaultId,
};
use std::collections::BTreeMap;

const MAX_SINGLE_REVISION_BYTES: u64 = 64 * 1024;
pub const MAX_S3_REVISION_METADATA_CACHE_BYTES: usize = 32 * 1024 * 1024;
const INTERNAL_PAGE_SIZE: usize = 128;
const MAX_EXTERNAL_PAGE_SIZE: usize = 1_000;

#[derive(Clone, Debug)]
struct StoredVerifiedRevision {
    revision_id: RevisionId,
    reference: S3RevisionRefV1,
    metadata: RemoteObject,
    json: Vec<u8>,
}

/// A complete, immutable view of **revision JSON objects** rooted in an
/// independently verified S3 manifest and bounded ancestor chain.
///
/// IDs are logical `revisions/<uuid>`, NOT user-relative file paths. The
/// object revision/content hash covers the revision JSON bytes, not the
/// content blob referenced by that revision.
///
/// The store never has an S3 client, filesystem handle, secret, or write
/// capability. No method may advance a confirmed sync baseline.
#[derive(Clone, Debug)]
pub struct S3VerifiedRevisionMetadataStore {
    vault_id: VaultId,
    snapshot_id: String,
    records: BTreeMap<String, StoredVerifiedRevision>,
    total_bytes: usize,
    max_total_bytes: usize,
    // Only a checked, complete DAG may be projected as a complete inventory.
    complete_dag: bool,
}

impl S3VerifiedRevisionMetadataStore {
    pub(super) fn new(
        vault_id: VaultId, snapshot_id: String, max_total_bytes: usize,
    ) -> Result<Self, S3HeadError> {
        if snapshot_id.is_empty() || snapshot_id.chars().any(char::is_control)
            || max_total_bytes == 0
            || max_total_bytes > MAX_S3_REVISION_METADATA_CACHE_BYTES
        {
            return Err(S3HeadError::SnapshotBudgetExceeded);
        }
        Ok(Self {
            vault_id,
            snapshot_id,
            records: BTreeMap::new(),
            total_bytes: 0,
            max_total_bytes,
            complete_dag: false,
        })
    }

    pub fn len(&self) -> usize { self.records.len() }
    pub fn is_empty(&self) -> bool { self.records.is_empty() }
    pub fn total_bytes(&self) -> usize { self.total_bytes }
    pub fn snapshot_id(&self) -> &str { &self.snapshot_id }

    /// Reuse is restricted to a previously fully verified canonical S3
    /// materialization (all blobs and entire DAG were pinned at that time).
    /// The caller must separately bind this old snapshot to a durable remote
    /// anchor from the exact same profile/vault and verify a new successor.
    pub(super) fn is_verified_for(&self, vault: VaultId, snapshot_id: &str) -> bool {
        self.complete_dag && self.vault_id == vault && self.snapshot_id == snapshot_id
    }

    pub(super) fn cached_revision(
        &self, id: RevisionId,
    ) -> Option<(&S3RevisionRefV1, &[u8])> {
        if !self.complete_dag { return None; }
        self.records.get(&format!("revisions/{id}"))
            .map(|item| (&item.reference, item.json.as_slice()))
    }

    pub(super) fn verified_entries(
        &self,
    ) -> impl Iterator<Item = (&S3RevisionRefV1, &[u8])> {
        self.records.values().map(|item| (&item.reference, item.json.as_slice()))
    }

    /// Project the fully checked remote *revision metadata* as an inventory.
    /// The vault ID is bound to the verified S3 keyspace, not supplied by the
    /// planner. This does not authorize local writes, deletion, or a baseline.
    pub fn verified_revision_inventory(&self) -> Result<RevisionInventory, S3HeadError> {
        if !self.complete_dag {
            return Err(S3HeadError::InvalidManifest);
        }
        Ok(RevisionInventory {
            vault_id: self.vault_id,
            snapshot_id: self.snapshot_id.clone(),
            complete: true,
            revisions: self.records.values().map(|item| item.revision_id).collect(),
        })
    }

    /// Re-check exact immutable bytes and identities even though the network
    /// stage already verified them. Never trust a JSON value merely because
    /// it arrived with a valid snapshot token.
    pub(super) fn accept(
        &mut self,
        reference: S3RevisionRefV1,
        json: Vec<u8>,
    ) -> Result<(), S3HeadError> {
        if self.complete_dag {
            return Err(S3HeadError::InvalidManifest);
        }
        if json.len() as u64 > MAX_SINGLE_REVISION_BYTES {
            return Err(S3HeadError::SnapshotBudgetExceeded);
        }
        let next_bytes = self.total_bytes.checked_add(json.len())
            .ok_or(S3HeadError::SnapshotBudgetExceeded)?;
        if next_bytes > self.max_total_bytes {
            return Err(S3HeadError::SnapshotBudgetExceeded);
        }
        let digest = blake3::hash(&json).to_hex().to_string();
        if digest != reference.revision_blake3 {
            return Err(S3HeadError::IntegrityMismatch);
        }
        let record: RevisionRecord = serde_json::from_slice(&json)
            .map_err(|_| S3HeadError::InvalidRevision)?;
        if record.id != reference.revision_id
            || record.document_id != reference.document_id
        {
            return Err(S3HeadError::InvalidRevision);
        }
        match (&record.operation, reference.blob_bytes) {
            (RevisionOperation::Tombstone { .. }, None) => {}
            (RevisionOperation::Content { .. } | RevisionOperation::Rename { .. }, Some(_)) => {}
            _ => return Err(S3HeadError::InvalidRevision),
        }
        let id = format!("revisions/{}", reference.revision_id);
        let metadata = RemoteObject {
            id: id.clone(),
            // Exact content-addressed JSON is an immutable provider version;
            // this is NOT the S3 ETag or an editor/history revision.
            revision: digest.clone(),
            byte_length: json.len() as u64,
            content_hash: Some(digest),
        };
        if self.records.contains_key(&id) {
            return Err(S3HeadError::InvalidRevision);
        }
        self.records.insert(id, StoredVerifiedRevision {
            revision_id: reference.revision_id, reference, metadata, json,
        });
        self.total_bytes = next_bytes;
        Ok(())
    }

    pub(super) fn validate_complete_dag(&mut self) -> Result<(), S3HeadError> {
        let mut dag = RevisionDag::new();
        for record in self.records.values() {
            let revision: RevisionRecord = serde_json::from_slice(&record.json)
                .map_err(|_| S3HeadError::InvalidRevision)?;
            dag.ingest(revision)?;
        }
        if dag.pending_len() != 0 || dag.active_len() != self.records.len() {
            return Err(S3HeadError::InvalidManifest);
        }
        self.complete_dag = true;
        Ok(())
    }

    fn cursor_offset(&self, cursor: Option<&str>) -> Result<usize, RemoteStoreError> {
        match cursor {
            None => Ok(0),
            Some(token) => {
                let prefix = format!("{}:", self.snapshot_id);
                let offset = token.strip_prefix(&prefix)
                    .filter(|value| !value.is_empty() && !value.starts_with('0'))
                    .and_then(|value| value.parse::<usize>().ok())
                    .ok_or(RemoteStoreError::InvalidCursor)?;
                if offset == 0 || offset >= self.records.len() {
                    return Err(RemoteStoreError::InvalidCursor);
                }
                Ok(offset)
            }
        }
    }
}

impl RemoteStore for S3VerifiedRevisionMetadataStore {
    fn capabilities(&self) -> ProviderCapabilities {
        ProviderCapabilities {
            conditional_create: false,
            conditional_replace: false,
            conditional_delete: false,
            snapshot_consistency: true,
            version_history: false,
            delta_feed: false,
        }
    }

    fn list_page(
        &self, continuation: Option<&str>, page_limit: usize,
    ) -> Result<RemotePage, RemoteStoreError> {
        if !(1..=MAX_EXTERNAL_PAGE_SIZE).contains(&page_limit) {
            return Err(RemoteStoreError::InvalidCursor);
        }
        let start = self.cursor_offset(continuation)?;
        let end = start.saturating_add(page_limit).min(self.records.len());
        let objects = self.records.values()
            .skip(start).take(end - start)
            .map(|entry| entry.metadata.clone())
            .collect();
        let complete = end == self.records.len();
        Ok(RemotePage {
            objects,
            next_cursor: if complete {
                None
            } else {
                Some(format!("{}:{end}", self.snapshot_id))
            },
            complete,
            snapshot_id: self.snapshot_id.clone(),
        })
    }

    fn read(&self, object_id: &str) -> Result<Vec<u8>, RemoteStoreError> {
        self.records.get(object_id)
            .map(|entry| entry.json.clone())
            .ok_or(RemoteStoreError::NotFound)
    }

    fn read_bounded(
        &self, object_id: &str, max_bytes: u64,
    ) -> Result<Vec<u8>, RemoteStoreError> {
        let item = self.records.get(object_id).ok_or(RemoteStoreError::NotFound)?;
        if item.json.len() as u64 > max_bytes {
            return Err(RemoteStoreError::ObjectTooLarge);
        }
        Ok(item.json.clone())
    }

    fn head(&self, object_id: &str) -> Result<RemoteObject, RemoteStoreError> {
        self.records.get(object_id)
            .map(|entry| entry.metadata.clone())
            .ok_or(RemoteStoreError::NotFound)
    }

    fn put(
        &mut self, _object_id: &str, _bytes: &[u8],
        _precondition: &RemotePrecondition,
    ) -> Result<RemoteWriteReceipt, RemoteStoreError> {
        Err(RemoteStoreError::PreconditionUnsupported)
    }

    fn delete(
        &mut self, _object_id: &str, _precondition: &RemotePrecondition,
    ) -> Result<(), RemoteStoreError> {
        Err(RemoteStoreError::PreconditionUnsupported)
    }
}

impl AwsS3ProbeClient {
    /// Prepare a synchronous RemoteStore OFF the UI thread. Only after
    /// S3 root, all immutable manifest shards, full revision DAG, all blobs,
    /// and bounded ancestor-chain have passed verification, fetch the exact
    /// immutable revision JSON again into a bounded in-memory snapshot.
    ///
    /// None means no S3 root exists: the caller MUST handle bootstrap
    /// separately, never interpret None as a verified empty remote vault.
    /// Changes to the root during materialization produce Conflict/Hold.
    pub async fn materialize_verified_revision_metadata_store(
        &self, max_total_bytes: usize,
    ) -> Result<Option<S3VerifiedRevisionMetadataStore>, S3HeadError> {
        if max_total_bytes == 0 || max_total_bytes > MAX_S3_REVISION_METADATA_CACHE_BYTES {
            return Err(S3HeadError::SnapshotBudgetExceeded);
        }
        let Some(snapshot) = self.pin_revision_snapshot().await? else {
            return Ok(None);
        };
        let mut view = S3VerifiedRevisionMetadataStore::new(
            self.keyspace.vault_id(), snapshot.snapshot_id.clone(), max_total_bytes,
        )?;
        let mut cursor = None;
        loop {
            let page = snapshot.page(cursor.as_deref(), INTERNAL_PAGE_SIZE)?;
            for reference in page.revisions {
                let key = self.keyspace.immutable_revision_key(reference.revision_id);
                let revision = self.get_bounded(&key, MAX_SINGLE_REVISION_BYTES).await?;
                view.accept(reference, revision.bytes)?;
            }
            if page.complete { break; }
            cursor = Some(page.next_cursor.ok_or(S3HeadError::InvalidCursor)?);
        }
        view.validate_complete_dag()?;

        // A remote writer may advance refs/current.json during preparation.
        // A previously valid immutable snapshot remains available remotely,
        // but it must not be mislabeled the current inventory for re-planning.
        // Read only the small root (HEAD/GET If-Match/HEAD); don't repeat the
        // expensive DAG download merely to test root identity.
        let current = match self.get_bounded(&self.keyspace.current_head_key(), 4096).await {
            Ok(value) => value,
            Err(S3TransportError::NotFound) => return Err(S3HeadError::Conflict),
            Err(error) => return Err(error.into()),
        };
        let pointer = S3HeadPointerV1::decode(&current.bytes, &self.keyspace)
            .map_err(|_| S3HeadError::InvalidManifest)?;
        let current_id = format!("{}:{}", pointer.manifest_id(), pointer.manifest_blake3());
        if current_id != view.snapshot_id {
            return Err(S3HeadError::Conflict);
        }
        Ok(Some(view))
    }
}

#[cfg(test)]
mod tests {
    include!("snapshot_store/snapshot_store_tests.rs");
}
