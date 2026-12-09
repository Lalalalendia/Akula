//! Exact binding admission and unique-record insertion.
use super::*;

pub(super) fn validate_profile(profile_id: &str, profile: &S3ConnectionProfile, verified: &S3VerifiedHead) -> Result<(), S3BindingError> {
    if profile_id.is_empty()
        || profile_id.len() > 96
        || !profile_id.bytes().all(|b| b.is_ascii_lowercase()
            || b.is_ascii_digit() || b == b'-' || b == b'_')
        || profile.validate().is_err()
        || verified.etag.is_empty()
        || verified.etag.len() > 256
        || verified.etag.bytes().any(|b| b.is_ascii_control())
    {
        return Err(S3BindingError::InvalidProfile);
    }
    Ok(())
}

pub(super) fn validate_existing_head(keyspace: &S3Keyspace, verified: &S3VerifiedHead) -> Result<(), S3BindingError> {
    // Require a self-consistent *existing* remote pointer and manifest.
    // An absent root is not automatically an empty synchronized vault.
    if verified.pointer.encode(keyspace).is_err()
        || verified.manifest.encode(keyspace).is_err()
        || verified.manifest.manifest_id != verified.pointer.manifest_id()
        || verified.manifest.generation != verified.pointer.generation()
        || verified.manifest.previous_manifest_id
            != verified.pointer.previous_manifest_id()
        || verified.manifest.digest(keyspace).ok().as_deref()
            != Some(verified.pointer.manifest_blake3())
    {
        return Err(S3BindingError::UnverifiedHead);
    }
    Ok(())
}

pub(super) fn insert_binding(tx: &Connection, proposal: &RegisteredS3Binding, profile_id: &str, scope_hash: &str, record_json: &[u8], digest: &str) -> Result<(), S3BindingError> {
    let exists: Option<String> = tx.query_row(
        "SELECT workspace_id FROM registered_s3_bindings
         WHERE remote_scope_hash = ?1 OR profile_id = ?2 LIMIT 1",
        params![scope_hash, profile_id],
        |r| r.get(0),
    ).optional()?;
    if exists.is_some() {
        return Err(S3BindingError::BindingConflict);
    }
    tx.execute(
        "INSERT INTO registered_s3_bindings
         (workspace_id, profile_id, remote_scope_hash, record_json, record_hash)
         VALUES (?1, ?2, ?3, ?4, ?5)",
        params![proposal.workspace_id.to_string(), profile_id, scope_hash, record_json, digest],
    )?;
    Ok(())
}
