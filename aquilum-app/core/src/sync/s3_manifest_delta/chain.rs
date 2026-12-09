//! Pure manifest-chain validation. No storage or publication authority.
use super::*;

pub(super) fn validate_limits(limits: S3ManifestDeltaLimits) -> Result<(), S3ManifestDeltaError> {
    if limits.max_frames == 0
        || limits.max_frames > MAX_FRAMES
        || limits.max_total_shard_refs == 0
        || limits.max_total_shard_refs > MAX_TOTAL_SHARD_REFS
    {
        return Err(S3ManifestDeltaError::InvalidLimits);
    }
    Ok(())
}

pub(super) fn decode_checkpoint(keyspace: &S3Keyspace, current_head: &S3HeadPointerV1, checkpoint_head: &S3HeadPointerV1, checkpoint_bytes: &[u8]) -> Result<S3ManifestV1, S3ManifestDeltaError> {
    checkpoint_head
        .encode(keyspace)
        .map_err(S3ManifestDeltaError::InvalidHead)?;
    let prior = decode_frame(keyspace, checkpoint_head.manifest_id(), checkpoint_head.manifest_blake3(), checkpoint_head.generation(), checkpoint_bytes)?;
    if prior.previous_manifest_id != checkpoint_head.previous_manifest_id()
    {
        return Err(S3ManifestDeltaError::ManifestGenerationMismatch);
    }
    if checkpoint_head.generation() > current_head.generation()
        || (checkpoint_head.generation() == current_head.generation()
            && checkpoint_head != current_head)
    {
        return Err(S3ManifestDeltaError::RootRollbackOrFork);
    }
    Ok(prior)
}

fn decode_frame(keyspace: &S3Keyspace, expected_id: OperationId, expected_hash: &str, expected_generation: u64, bytes: &[u8]) -> Result<S3ManifestV1, S3ManifestDeltaError> {
    if blake3::hash(bytes).to_hex().as_str() != expected_hash {
        return Err(S3ManifestDeltaError::ManifestDigestMismatch);
    }
    let manifest = S3ManifestV1::decode(keyspace, expected_id, bytes)
        .map_err(S3ManifestDeltaError::InvalidManifest)?;
    if manifest.generation != expected_generation {
        return Err(S3ManifestDeltaError::ManifestGenerationMismatch);
    }
    Ok(manifest)
}

fn check_checkpoint(prior: Option<&(&S3HeadPointerV1, S3ManifestV1)>, expected_generation: u64, expected_id: OperationId, expected_hash: &str, latest: &S3ManifestV1, index: usize, frame_count: usize) -> Result<Option<S3ManifestDeltaOutcome>, S3ManifestDeltaError> {
    if let Some((checkpoint_head, checkpoint_manifest)) = prior {
        if expected_generation == checkpoint_head.generation() {
            if expected_id != checkpoint_head.manifest_id()
                || expected_hash != checkpoint_head.manifest_blake3()
            {
                return Ok(Some(S3ManifestDeltaOutcome::RequiresVerifiedSnapshot(
                    S3ManifestSnapshotReason::NoCommonAncestor,
                )));
            }
            if index + 1 != frame_count {
                return Err(S3ManifestDeltaError::ExtraFrames);
            }
            return build_result(latest, Some(checkpoint_manifest), index + 1).map(Some);
        }
        if expected_generation < checkpoint_head.generation() {
            return Err(S3ManifestDeltaError::InvalidChain);
        }
    }
    Ok(None)
}

fn advance_link(manifest: S3ManifestV1, has_prior: bool, latest: &S3ManifestV1, index: usize, frame_count: usize, expected_id: &mut OperationId, expected_hash: &mut String, expected_generation: &mut u64) -> Result<Option<S3ManifestDeltaOutcome>, S3ManifestDeltaError> {
    match (manifest.previous_manifest_id, manifest.previous_manifest_blake3) {
        (None, None) => {
            if has_prior {
                return Ok(Some(S3ManifestDeltaOutcome::RequiresVerifiedSnapshot(
                    S3ManifestSnapshotReason::NoCommonAncestor,
                )));
            }
            if index + 1 != frame_count {
                return Err(S3ManifestDeltaError::ExtraFrames);
            }
            return build_result(latest, None, index + 1).map(Some);
        }
        (Some(parent_id), Some(parent_hash)) => {
            *expected_generation = expected_generation
                .checked_sub(1)
                .ok_or(S3ManifestDeltaError::InvalidChain)?;
            if *expected_generation == 0 {
                return Err(S3ManifestDeltaError::InvalidChain);
            }
            *expected_id = parent_id;
            *expected_hash = parent_hash;
        }
        _ => return Err(S3ManifestDeltaError::InvalidChain),
    }
    Ok(None)
}

pub(super) fn inspect_frames(keyspace: &S3Keyspace, current_head: &S3HeadPointerV1, prior: Option<&(&S3HeadPointerV1, S3ManifestV1)>, newest_first: &[Vec<u8>], limits: S3ManifestDeltaLimits) -> Result<S3ManifestDeltaOutcome, S3ManifestDeltaError> {
    let mut expected_id = current_head.manifest_id();
    let mut expected_hash = current_head.manifest_blake3().to_owned();
    let mut expected_generation = current_head.generation();
    let mut latest: Option<S3ManifestV1> = None;
    let mut seen_ids = BTreeSet::new();
    let mut total_shards = 0usize;

    for (index, bytes) in newest_first.iter().enumerate() {
        let manifest = decode_frame(keyspace, expected_id, &expected_hash, expected_generation, bytes)?;
        if !seen_ids.insert(manifest.manifest_id) {
            return Err(S3ManifestDeltaError::InvalidChain);
        }
        if index == 0
            && manifest.previous_manifest_id != current_head.previous_manifest_id()
        {
            return Err(S3ManifestDeltaError::RootPreviousMismatch);
        }
        if latest.is_none() {
            latest = Some(manifest.clone());
        }
        total_shards = total_shards.saturating_add(manifest.shards.len());
        if total_shards > limits.max_total_shard_refs {
            return Ok(S3ManifestDeltaOutcome::RequiresVerifiedSnapshot(
                S3ManifestSnapshotReason::TooManyShardReferences,
            ));
        }

        if let Some(outcome) = advance_link(manifest, prior.is_some(), latest.as_ref().unwrap(), index, newest_first.len(), &mut expected_id, &mut expected_hash, &mut expected_generation)? {
            return Ok(outcome);
        }

        if let Some(outcome) = check_checkpoint(prior, expected_generation, expected_id, &expected_hash, latest.as_ref().unwrap(), index, newest_first.len())? {
            return Ok(outcome);
        }
    }

    if newest_first.len() == limits.max_frames {
        Ok(S3ManifestDeltaOutcome::RequiresVerifiedSnapshot(
            S3ManifestSnapshotReason::TooManyFrames,
        ))
    } else {
        Ok(S3ManifestDeltaOutcome::NeedOlderManifest {
            manifest_id: expected_id,
            expected_blake3: expected_hash,
            generation: expected_generation,
        })
    }
}
