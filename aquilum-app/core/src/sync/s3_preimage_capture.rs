//! SYNC-APPLY-P0a: S3-bound protective ORIGINAL capture, with no local apply.
//!
//! Reuses host RegisteredReadAdmission and SqliteProtectionStore. Holding the
//! external custody lock over the existing pinned File Gate read and SQLite
//! FULL/WAL preimage commit makes this a cooperative preparation step ONLY.
//!
//! A recovered preimage is NOT a native write receipt, protection from a
//! hostile same-user process, permission to overwrite, or a local baseline
//! acknowledgment. No filesystem mutation or journal advancement is exposed.

use std::path::Path;

use super::{
    ConfirmedBaseline, JournalAction, JournalError, JournalPhase, JournalRecord,
    OperationId, S3ConnectionProfile, S3Keyspace, SqliteDagStore,
    SqliteSyncJournal,
    VaultPortError,
};
use super::journal::ReadOnlyExistingReplaceAttempt;
use super::filegate_custody_identity::{
    CustodyBindingError, SqliteCustodyIdentityStore,
};
use super::host_admission::{BoundCaptureError, RegisteredReadAdmission};
use super::profile_binding::{
    self, RegisteredS3Binding, SqliteRegisteredS3Bindings,
};
use super::protection_store::{
    ProtectionOutcome, ProtectionStoreError, SqliteProtectionStore,
};

#[allow(dead_code)]
#[derive(Debug)]
pub(crate) enum S3ProtectedPreimageError {
    InvalidRegisteredProfile,
    InvalidStagedUpdate,
    PreviousBaselineChanged,
    UnsafeAppdata,
    Admission(VaultPortError),
    Journal(JournalError),
    Capture(BoundCaptureError),
    Protection(ProtectionStoreError),
    Custody(CustodyBindingError),
}

impl From<VaultPortError> for S3ProtectedPreimageError {
    fn from(v: VaultPortError) -> Self { Self::Admission(v) }
}
impl From<JournalError> for S3ProtectedPreimageError {
    fn from(v: JournalError) -> Self { Self::Journal(v) }
}
impl From<ProtectionStoreError> for S3ProtectedPreimageError {
    fn from(v: ProtectionStoreError) -> Self { Self::Protection(v) }
}
impl From<BoundCaptureError> for S3ProtectedPreimageError {
    fn from(v: BoundCaptureError) -> Self { Self::Capture(v) }
}
impl From<CustodyBindingError> for S3ProtectedPreimageError {
    fn from(v: CustodyBindingError) -> Self { Self::Custody(v) }
}

/// Check the persisted operation AND previous confirmed document baseline.
/// A cloud HEAD/ETag, metadata-only V2 preview or arbitrarily staged bytes
/// are not proof of an eligible replacement. This is merely a protective
/// snapshot gate; the future native executor must re-verify ancestry, heads,
/// bytes, editor state, OS identities and mutation authority independently.
fn eligible_update(
    journal: &SqliteSyncJournal,
    operation: OperationId,
    binding: &RegisteredS3Binding,
    keyspace: &S3Keyspace,
    expected_local_hash: &str,
) -> Result<JournalRecord, S3ProtectedPreimageError> {
    let invalid = || S3ProtectedPreimageError::InvalidStagedUpdate;
    let record = journal.get(operation)?.ok_or_else(invalid)?;
    let intent = &record.intent;
    if record.phase != JournalPhase::Staged
        || intent.action != JournalAction::StageDownload
        || intent.remote_guard.is_some()
        || intent.operation_id != operation
        || intent.vault_id != binding.vault_id
        || intent.profile_id != binding.profile_id
        || intent.expected_baseline.is_none()
        || intent.revision_id == intent.expected_baseline.unwrap()
        || record.staged_hash.as_deref()
            != Some(intent.expected_content_hash.as_str())
    {
        return Err(invalid());
    }
    let blob_key = keyspace.immutable_blob_key(&intent.expected_content_hash)
        .map_err(|_| invalid())?;
    if intent.remote_object_id != blob_key {
        return Err(invalid());
    }
    if intent.path.as_str().split('/').any(|part|
        part.eq_ignore_ascii_case(".aquilum")
            || part.eq_ignore_ascii_case(".trash")
            || part.eq_ignore_ascii_case(".git"))
    {
        return Err(invalid());
    }
    validate_previous_update_baseline(journal, intent, expected_local_hash)?;
    Ok(record)
}

/// Take a durable copy of an EXISTING, closed, hash-identical local original.
///
/// Neither protected bytes nor any custody proof are accepted from S3. The
/// target is derived from the previously journaled relative path and the
/// local baseline hash, read from a pinned registered Core workspace.
/// The existing protected-original database is never placed in the vault.
/// The OS custody lock spans all local reads and the SQLite FULL commit.
///
/// Safe failure: a backup may already have committed if a final check fails.
/// Such a record is forensic evidence only; callers must not interpret a
/// returned Ok or Err as authorizing local file replacement or baseline
/// progression. A later implementation needs a separately verified native
/// protected mutation transaction.
#[allow(dead_code)]
pub(crate) fn capture_registered_s3_update_preimage(
    admission: &RegisteredReadAdmission<'_>,
    bindings: &SqliteRegisteredS3Bindings,
    profile: &S3ConnectionProfile,
    keyspace: &S3Keyspace,
    custody: &SqliteCustodyIdentityStore,
    custody_scope: &Path,
    journal: &SqliteSyncJournal,
    protected: &mut SqliteProtectionStore,
    operation: OperationId,
    expected_local_hash: &str,
) -> Result<ProtectionOutcome, S3ProtectedPreimageError> {
    admission.recheck_registered_root()?;
    let root = admission.registered_root_path();
    // A SQLite WAL/SHM shadow inside the sync vault is never acceptable.
    // Both pre-existing files must be validated BEFORE protection writes.
    journal.require_appdata_outside_vault(root)?;
    profile_binding::validate_appdata_location(
        admission, protected.database_path(),
    ).map_err(|_| S3ProtectedPreimageError::UnsafeAppdata)?;
    let binding = require_update_binding(admission, bindings, profile, keyspace)?;
    let original_record = eligible_update(journal, operation, &binding, keyspace, expected_local_hash)?;
    let outcome = custody.with_cooperative_writer_lifetime(
        admission, binding.vault_id, custody_scope, || {
            require_unchanged_preparation(admission, bindings, journal, &binding, keyspace,
                operation, expected_local_hash, &original_record)?;
            let saved = admission.preserve_closed_original(
                &original_record.intent.path, expected_local_hash,
                operation, protected,
            )?;
            // A post-commit error must remain HOLD, not a forged receipt.
            if eligible_update(
                journal, operation, &binding, keyspace, expected_local_hash,
            )?.intent != original_record.intent
                || bindings.load_for_registered(admission).ok().flatten().as_ref() != Some(&binding)
            {
                return Err(S3ProtectedPreimageError::PreviousBaselineChanged);
            }
            verify_protected_copy(protected, operation, &original_record, expected_local_hash)?;
            Ok(saved)
        },
    )?;
    outcome
}

/// Register an irreversible, read-only update attempt AFTER a durable
/// protected original and verified staged S3 blob already exist.
///
/// The external cooperative OS lock spans BOTH pinned original revalidation
/// and the conditional SQLite WAL/FULL attempt claim. All missing proofs fail
/// closed. A committed claim followed by lost ACK or failed post-check stays
/// HOLD, never automatically replayed. This function creates NO file and
/// does not mint a native mutation receipt or promote a baseline.
#[allow(dead_code)]
pub(crate) fn fence_registered_s3_replace_attempt_once(
    admission: &RegisteredReadAdmission<'_>,
    bindings: &SqliteRegisteredS3Bindings,
    profile: &S3ConnectionProfile,
    keyspace: &S3Keyspace,
    custody: &SqliteCustodyIdentityStore,
    custody_scope: &Path,
    journal: &mut SqliteSyncJournal,
    cache: &SqliteDagStore,
    protected: &SqliteProtectionStore,
    operation: OperationId,
    expected_local_hash: &str,
) -> Result<ReadOnlyExistingReplaceAttempt, S3ProtectedPreimageError> {
    admission.recheck_registered_root()?;
    let root = admission.registered_root_path();
    journal.require_appdata_outside_vault(root)?;
    cache.require_appdata_outside_vault(root)
        .map_err(|_| S3ProtectedPreimageError::UnsafeAppdata)?;
    profile_binding::validate_appdata_location(
        admission, protected.database_path(),
    ).map_err(|_| S3ProtectedPreimageError::UnsafeAppdata)?;

    let binding = require_update_binding(admission, bindings, profile, keyspace)?;
    let record = eligible_update(journal, operation, &binding, keyspace, expected_local_hash)?;
    let _staged = verify_staged_replace_blob(cache, &record)?;
    let result = custody.with_cooperative_writer_lifetime(
        admission,binding.vault_id,custody_scope,|| {
            require_unchanged_preparation(admission, bindings, journal, &binding, keyspace,
                operation, expected_local_hash, &record)?;
            // Core reserves a CLOSED editor document and uses pinned OS
            // reads under the real File Gate for exact file identity.
            admission.revalidate_bound_preimage(
                &record.intent.path,expected_local_hash,operation,protected,
            )?;
            let preimage=protected.read_bound_preimage(operation)?
                .ok_or(ProtectionStoreError::UnboundOriginal)?;
            let claim = journal.record_existing_replace_attempt_once(&record.intent, &preimage)?;
            // Uncertainty after claim does NOT release the fence.
            admission.revalidate_bound_preimage(
                &record.intent.path,expected_local_hash,operation,protected,
            )?;
            if eligible_update(
                journal,operation,&binding,keyspace,expected_local_hash,
            )?.intent != record.intent {
                return Err(S3ProtectedPreimageError::PreviousBaselineChanged);
            }
            Ok(claim)
        },
    )?;
    result
}

fn validate_previous_update_baseline(journal: &SqliteSyncJournal, intent: &super::OperationIntent, expected_local_hash: &str) -> Result<(), S3ProtectedPreimageError> {
    let baseline: ConfirmedBaseline = journal.baseline(intent.vault_id, intent.document_id)?
        .ok_or(S3ProtectedPreimageError::PreviousBaselineChanged)?;
    if Some(baseline.revision_id) != intent.expected_baseline
        || baseline.profile_id != intent.profile_id
        || baseline.content_hash != expected_local_hash
    {
        return Err(S3ProtectedPreimageError::PreviousBaselineChanged);
    }
    // The baseline table does not store a logical pathname. Never use an
    // apparently matching revision/hash to capture the wrong local file:
    // recover the original committed operation and bind its exact path,
    // document identity and revision to this staged update. Renames need
    // their own explicit DAG admission, not this preimage bridge.
    let previous = journal.get(baseline.operation_id)?
        .ok_or(S3ProtectedPreimageError::PreviousBaselineChanged)?;
    if previous.phase != JournalPhase::Committed
        || previous.intent.operation_id != baseline.operation_id
        || previous.intent.vault_id != baseline.vault_id
        || previous.intent.document_id != baseline.document_id
        || previous.intent.profile_id != baseline.profile_id
        || previous.intent.revision_id != baseline.revision_id
        || previous.intent.expected_content_hash != baseline.content_hash
        || previous.intent.path != intent.path
    {
        return Err(S3ProtectedPreimageError::PreviousBaselineChanged);
    }
    Ok(())
}

fn require_update_binding(admission: &RegisteredReadAdmission<'_>, bindings: &SqliteRegisteredS3Bindings, profile: &S3ConnectionProfile, keyspace: &S3Keyspace) -> Result<RegisteredS3Binding, S3ProtectedPreimageError> {
    let binding = bindings.load_for_registered(admission)
        .map_err(|_| S3ProtectedPreimageError::InvalidRegisteredProfile)?
        .ok_or(S3ProtectedPreimageError::InvalidRegisteredProfile)?;
    if !binding.matches_remote(profile, keyspace) {
        return Err(S3ProtectedPreimageError::InvalidRegisteredProfile);
    }
    Ok(binding)
}

fn require_unchanged_preparation(
    admission: &RegisteredReadAdmission<'_>, bindings: &SqliteRegisteredS3Bindings,
    journal: &SqliteSyncJournal, binding: &RegisteredS3Binding, keyspace: &S3Keyspace,
    operation: OperationId, expected_local_hash: &str, record: &JournalRecord,
) -> Result<(), S3ProtectedPreimageError> {
    if bindings.load_for_registered(admission).ok().flatten().as_ref() != Some(binding) {
        return Err(S3ProtectedPreimageError::InvalidRegisteredProfile);
    }
    if eligible_update(journal, operation, binding, keyspace, expected_local_hash)?.intent != record.intent {
        return Err(S3ProtectedPreimageError::InvalidStagedUpdate);
    }
    Ok(())
}

fn verify_protected_copy(protected: &SqliteProtectionStore, operation: OperationId, original_record: &JournalRecord, expected_local_hash: &str) -> Result<(), S3ProtectedPreimageError> {
    let copy = protected.read_bound_preimage(operation)?
        .ok_or(ProtectionStoreError::UnboundOriginal)?;
    if copy.original.path != original_record.intent.path
        || copy.original.content_hash != expected_local_hash
        || blake3::hash(&copy.original.bytes).to_hex().as_str() != expected_local_hash
    {
        return Err(S3ProtectedPreimageError::Protection(ProtectionStoreError::CorruptedRecord));
    }
    Ok(())
}

fn verify_staged_replace_blob(cache: &SqliteDagStore, record: &JournalRecord) -> Result<Vec<u8>, S3ProtectedPreimageError> {
    // Hash-checked staged blob is a necessary gate but NEVER an executor
    // capability. A missing/oversized cache entry cannot claim an attempt.
    let staged = cache.verified_blob(&record.intent.expected_content_hash)
        .map_err(|_| S3ProtectedPreimageError::InvalidStagedUpdate)?;
    if staged.len() > super::protection_store::MAX_PROTECTED_ORIGINAL_BYTES
        || blake3::hash(&staged).to_hex().as_str() != record.intent.expected_content_hash
    {
        return Err(S3ProtectedPreimageError::InvalidStagedUpdate);
    }
    Ok(staged)
}

#[cfg(test)]
mod tests {
    include!("s3_preimage_capture_tests.rs");
}
