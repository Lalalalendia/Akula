//! Exact receipt-field validation; no automatic recovery or apply authority.
use super::*;

impl InertExistingReplaceReceiptCandidate {
    /// Check every field, not only the outer SQLite payload digest.
    pub(super) fn check_fields(&self) -> JournalResult<()> {
        let good_hash = |v: &str| v.len() == 64
            && v.bytes().all(|c| c.is_ascii_digit() || (b'a'..=b'f').contains(&c));
        if !good_hash(&self.preimage_hash)
            || !good_hash(&self.target_hash)
            || self.preimage_hash == self.target_hash
            || !good_hash(&self.intent_digest)
            || !good_hash(&self.history_hash)
            || self.history_hash != self.target_hash
            || self.history_version_id.is_empty()
            || self.history_version_id.len() > 255
            || self.history_version_id.chars().any(|c|
                c.is_control() || c == '/' || c == '\\')
            || self.target_length > 32 * 1024 * 1024
            || self.original_length > 32 * 1024 * 1024
            || self.history_length != self.target_length
        {
            return Err(JournalError::InvalidTransition);
        }
        self.check_file_identities()
    }

    fn check_file_identities(&self) -> JournalResult<()> {
        if self.original_root.device == 0 || self.original_root.file == 0
            || self.original_file.device == 0 || self.original_file.file == 0
            || self.published_file.device == 0 || self.published_file.file == 0
            || self.original_root.device != self.original_file.device
            || self.original_root.device != self.published_file.device
            || self.published_file == self.original_file
        {
            return Err(JournalError::InvalidTransition);
        }
        Ok(())
    }
}

impl InertExistingReplaceReceiptCandidate {
    pub(super) fn require_matching_claim(&self, claim: &ReadOnlyExistingReplaceAttempt, error: JournalError) -> JournalResult<()> {
        if self.operation_id != claim.operation_id
            || self.vault_id != claim.vault_id
            || self.document_id != claim.document_id
            || self.path != claim.path
            || self.baseline_revision != claim.baseline_revision
            || self.baseline_operation != claim.baseline_operation
            || self.intent_digest != claim.intent_digest
            || self.preimage_hash != claim.preimage_hash
            || self.target_hash != claim.target_hash
            || self.original_root != claim.root
            || self.original_file != claim.original_file
            || self.original_length != claim.original_length
        {
            return Err(error);
        }
        Ok(())
    }
}
