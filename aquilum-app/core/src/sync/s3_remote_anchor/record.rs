//! Durable remote observation validation and writes; no apply authority.
use super::*;

pub(super) fn verified_anchor_bytes(scope: &S3RemoteAnchorScope, verified: &S3VerifiedHead, pinned: &S3PinnedRevisionSnapshot) -> Result<(Vec<u8>, Vec<u8>), S3RemoteAnchorError> {
    if !valid_etag(&verified.etag) {
        return Err(S3RemoteAnchorError::InvalidEvidence);
    }

    let head_json = verified.pointer.encode(&scope.keyspace)?;
    let manifest_bytes = verified.manifest.encode(&scope.keyspace)?;
    let expected_snapshot_id = format!(
        "{}:{}",
        verified.pointer.manifest_id(),
        verified.pointer.manifest_blake3(),
    );
    if verified.manifest.manifest_id != verified.pointer.manifest_id()
        || verified.manifest.generation != verified.pointer.generation()
        || verified.manifest.previous_manifest_id
            != verified.pointer.previous_manifest_id()
        || blake3::hash(&manifest_bytes).to_hex().as_str()
            != verified.pointer.manifest_blake3()
        || pinned.snapshot_id != expected_snapshot_id
        || pinned.len() != verified.manifest.total_revisions as usize
    {
        return Err(S3RemoteAnchorError::InvalidEvidence);
    }
    Ok((head_json, manifest_bytes))
}

pub(super) fn unchanged_anchor(previous: Option<&S3RemoteAnchor>, verified: &S3VerifiedHead, manifest_bytes: &[u8], newest_first: &[Vec<u8>]) -> Result<bool, S3RemoteAnchorError> {
    if let Some(prior) = previous {
        if verified.pointer == prior.pointer {
            if verified.etag != prior.etag || manifest_bytes != prior.manifest_bytes.as_slice()
                || !newest_first.is_empty()
            {
                return Err(S3RemoteAnchorError::VersionRewritten);
            }
            return Ok(true);
        }
        if verified.pointer.generation() <= prior.pointer.generation() {
            return Err(S3RemoteAnchorError::RollbackOrFork);
        }
    }
    Ok(false)
}

pub(super) fn verify_anchor_ancestry(scope: &S3RemoteAnchorScope, verified: &S3VerifiedHead, previous: Option<&S3RemoteAnchor>, manifest_bytes: &[u8], newest_first: &[Vec<u8>]) -> Result<(), S3RemoteAnchorError> {
    if newest_first.first().map(Vec::as_slice) != Some(manifest_bytes) {
        return Err(S3RemoteAnchorError::IncompleteAncestry);
    }
    let prior_pair = previous.map(|prior| {
        (&prior.pointer, prior.manifest_bytes.as_slice())
    });
    let result = inspect_s3_manifest_delta(
        &scope.keyspace,
        &verified.pointer,
        prior_pair,
        newest_first,
        S3ManifestDeltaLimits::default(),
    )?;
    match result {
        S3ManifestDeltaOutcome::Complete { base, .. }
            if (previous.is_none() && base == S3ManifestDeltaBase::Genesis)
                || (previous.is_some()
                    && base == S3ManifestDeltaBase::VerifiedCheckpoint) => {}
        S3ManifestDeltaOutcome::RequiresVerifiedSnapshot(_) => {
            return Err(S3RemoteAnchorError::VerifiedSnapshotRequired);
        }
        S3ManifestDeltaOutcome::NeedOlderManifest { .. } => {
            return Err(S3RemoteAnchorError::IncompleteAncestry);
        }
        _ => return Err(S3RemoteAnchorError::InvalidEvidence),
    }
    Ok(())
}

pub(super) fn write_anchor(tx: &Connection, scope: &S3RemoteAnchorScope, verified: &S3VerifiedHead, head_json: &[u8], manifest_bytes: &[u8], previous: Option<&S3RemoteAnchor>) -> Result<S3RemoteAnchorOutcome, S3RemoteAnchorError> {
    let receipt = record_digest(
        &scope.fingerprint, head_json, &verified.etag, manifest_bytes,
    );
    if let Some(old) = previous {
        let old_json = old.pointer.encode(&scope.keyspace)?;
        let old_receipt = record_digest(
            &scope.fingerprint, &old_json, &old.etag, &old.manifest_bytes,
        );
        let updated = tx.execute(
            "UPDATE s3_remote_anchor_v1
             SET head_json=?3,head_etag=?4,manifest_bytes=?5,receipt_digest=?6
             WHERE profile_id=?1 AND vault_id=?2 AND receipt_digest=?7
               AND scope_fingerprint=?8",
            params![
                scope.profile_id, scope.vault_id.to_string(),
                head_json, verified.etag, manifest_bytes, receipt,
                old_receipt, scope.fingerprint,
            ],
        )?;
        if updated != 1 {
            return Err(S3RemoteAnchorError::RollbackOrFork);
        }
        Ok(S3RemoteAnchorOutcome::Advanced)
    } else {
        tx.execute(
            "INSERT INTO s3_remote_anchor_v1
                (profile_id,vault_id,scope_fingerprint,head_json,head_etag,
                 manifest_bytes,receipt_digest)
             VALUES (?1,?2,?3,?4,?5,?6,?7)",
            params![
                scope.profile_id, scope.vault_id.to_string(), scope.fingerprint,
                head_json, verified.etag, manifest_bytes, receipt,
            ],
        )?;
        Ok(S3RemoteAnchorOutcome::Inserted)
    }
}
