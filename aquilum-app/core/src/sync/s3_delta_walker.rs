//! SYNC-DELTA-01d: bounded read-only S3 walk of canonical manifest ancestors.
//!
//! Reads only current head and immutable manifest objects. Uses the same
//! HEAD -> If-Match GET -> HEAD bounded transport as the existing S3 probe.
//! Does NOT authenticate a publisher or turn metadata hints into a complete
//! verified snapshot, local File Gate permission or journal acknowledgement.
//!
//! The supplied checkpoint must be previously durably verified and bound to
//! this exact storage account, bucket, prefix and vault by the calling layer.
//! That durable checkpoint mechanism remains a prerequisite for activation.
//! Absence of an object or broken history is NEVER permission to delete data.

use super::s3::{S3HeadPointerV1, S3Keyspace};
use super::s3_head_probe::{
    check_readback, observe_with, BoundedReader, S3HeadReadError, S3ObservedHead,
};
use super::s3_manifest::MAX_MANIFEST_BYTES;
use super::s3_manifest_delta::{
    inspect_s3_manifest_delta, S3ManifestDeltaError, S3ManifestDeltaLimits,
    S3ManifestDeltaOutcome,
};
use super::s3_transport::{AwsS3ProbeClient, S3TransportError};

const MAX_WALK_MANIFEST_BYTES: usize = 16 * 1024 * 1024;

/// Already trusted, immutable checkpoint bytes; this structure itself does not
/// prove the remote storage profile binding, identity or authorization.
#[derive(Clone, Copy, Debug)]
pub struct S3DeltaWalkCheckpoint<'a> {
    pub pointer: &'a S3HeadPointerV1,
    pub manifest_bytes: &'a [u8],
}

/// Read-only candidate result from one stable remote-head observation.
/// Shard candidates must still pass the existing verified S3 pinning path.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct S3DeltaWalkPreview {
    pub observed_head: S3ObservedHead,
    pub outcome: S3ManifestDeltaOutcome,
    pub immutable_manifests_read: usize,
    pub manifest_bytes_read: usize,
    /// Exact immutable manifest frames newest-first, already checked against
    /// the stable root and each BLAKE3-linked parent by this bounded walker.
    /// Internal only: later history-retention checks must still verify every
    /// referenced shard and the complete revision DAG before reporting hints.
    pub(crate) verified_manifest_frames: Vec<Vec<u8>>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum S3DeltaWalkError {
    Head(S3HeadReadError),
    Read(S3TransportError),
    Delta(S3ManifestDeltaError),
    /// The S3 read returned internally inconsistent object bytes/metadata.
    InvalidManifestReadback,
    /// A newer (or differently ETagged) root appeared during the chain walk.
    HeadChangedDuringWalk,
    /// Hold and request an independent verified snapshot / replan.
    TotalManifestBudgetExceeded,
}

impl From<S3HeadReadError> for S3DeltaWalkError {
    fn from(value: S3HeadReadError) -> Self {
        Self::Head(value)
    }
}
impl From<S3TransportError> for S3DeltaWalkError {
    fn from(value: S3TransportError) -> Self {
        Self::Read(value)
    }
}
impl From<S3ManifestDeltaError> for S3DeltaWalkError {
    fn from(value: S3ManifestDeltaError) -> Self {
        Self::Delta(value)
    }
}

/// Read-only network walker over the existing immutable S3ManifestV1 chain.
///
/// The latest root is observed, every required ancestor is fetched by exact
/// ID and BLAKE3 (never ListObjectsV2), and the root is checked again before
/// returning an advisory candidate plan. This does NOT call read_verified_head
/// or pin_revision_snapshot and must not be treated as a substitute for them.
pub async fn walk_s3_manifest_delta(
    client: &AwsS3ProbeClient,
    keyspace: &S3Keyspace,
    checkpoint: Option<S3DeltaWalkCheckpoint<'_>>,
    limits: S3ManifestDeltaLimits,
) -> Result<S3DeltaWalkPreview, S3DeltaWalkError> {
    walk_with(client, keyspace, checkpoint, limits).await
}

pub(super) async fn walk_with<R: BoundedReader>(
    reader: &R,
    keyspace: &S3Keyspace,
    checkpoint: Option<S3DeltaWalkCheckpoint<'_>>,
    limits: S3ManifestDeltaLimits,
) -> Result<S3DeltaWalkPreview, S3DeltaWalkError> {
    let initial = observe_with(reader, keyspace).await?;
    let checkpoint_pair = checkpoint
        .as_ref()
        .map(|entry| (entry.pointer, entry.manifest_bytes));
    let mut newest_first = Vec::new();
    let mut total_bytes = 0usize;

    let outcome = loop {
        match inspect_s3_manifest_delta(
            keyspace,
            initial.pointer(),
            checkpoint_pair,
            &newest_first,
            limits,
        )? {
            S3ManifestDeltaOutcome::NeedOlderManifest {
                manifest_id,
                expected_blake3,
                ..
            } => {
                let key = keyspace.immutable_manifest_key(manifest_id);
                let fetched = reader
                    .read_bounded(&key, MAX_MANIFEST_BYTES as u64)
                    .await?;
                check_readback(&fetched, MAX_MANIFEST_BYTES as u64)
                    .map_err(|_| S3DeltaWalkError::InvalidManifestReadback)?;
                if fetched.blake3 != expected_blake3 {
                    return Err(S3DeltaWalkError::Delta(
                        S3ManifestDeltaError::ManifestDigestMismatch,
                    ));
                }
                total_bytes = total_bytes
                    .checked_add(fetched.bytes.len())
                    .ok_or(S3DeltaWalkError::TotalManifestBudgetExceeded)?;
                if total_bytes > MAX_WALK_MANIFEST_BYTES {
                    return Err(S3DeltaWalkError::TotalManifestBudgetExceeded);
                }
                newest_first.push(fetched.bytes);
            }
            result => break result,
        }
    };

    // A consistent historical set of immutable manifests is not enough:
    // another writer may have changed the only mutable root in the meantime.
    // Compare the opaque ETag AND original bytes AND strict root pointer.
    let final_head = observe_with(reader, keyspace).await?;
    if final_head != initial {
        return Err(S3DeltaWalkError::HeadChangedDuringWalk);
    }

    Ok(S3DeltaWalkPreview {
        observed_head: initial,
        outcome,
        immutable_manifests_read: newest_first.len(),
        manifest_bytes_read: total_bytes,
        verified_manifest_frames: newest_first,
    })
}

#[cfg(test)]
mod tests {
    include!("s3_delta_walker_tests.rs");
}
