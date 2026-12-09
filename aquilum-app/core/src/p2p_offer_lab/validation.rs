//! Metadata checks for the consent-only offer. No file or transfer authority.
use super::{
    valid_label, OfferError, OfferV1, MAX_BATCH_BYTES, MAX_FILES, MAX_ITEM_BYTES, MAX_TTL_SECS,
    SCHEMA,
};
use std::collections::BTreeSet;

impl OfferV1 {
    pub fn validate(&self, now: u64) -> Result<(), OfferError> {
        if self.schema != SCHEMA {
            return Err(OfferError::UnsupportedSchema);
        }
        let ttl = self
            .expires_unix
            .checked_sub(self.created_unix)
            .ok_or(OfferError::InvalidMetadata)?;
        if ttl == 0
            || ttl > MAX_TTL_SECS
            || self.offer_id.is_nil()
            || self.nonce.iter().all(|&b| b == 0)
            || self.sender.device_id.as_uuid().is_nil()
            || self.receiver.device_id.as_uuid().is_nil()
            || self.sender.device_id == self.receiver.device_id
            || self.sender.endpoint_id == self.receiver.endpoint_id
            || self.sender.endpoint_id.iter().all(|&b| b == 0)
            || self.receiver.endpoint_id.iter().all(|&b| b == 0)
            || self.files.is_empty()
        {
            return Err(OfferError::InvalidMetadata);
        }
        if self.files.len() > MAX_FILES {
            return Err(OfferError::TooLarge);
        }
        if now < self.created_unix {
            return Err(OfferError::NotYetValid);
        }
        if now >= self.expires_unix {
            return Err(OfferError::Expired);
        }
        self.validate_files()
    }

    fn validate_files(&self) -> Result<(), OfferError> {
        let mut labels = BTreeSet::new();
        let mut roots = BTreeSet::new();
        let mut total = 0u64;
        for file in &self.files {
            if !valid_label(&file.label)
                || file.blake3_root.iter().all(|&b| b == 0)
                || !labels.insert(file.label.to_lowercase())
                || !roots.insert(file.blake3_root)
            {
                return Err(OfferError::InvalidMetadata);
            }
            if file.bytes == 0 || file.bytes > MAX_ITEM_BYTES {
                return Err(OfferError::TooLarge);
            }
            total = total.checked_add(file.bytes).ok_or(OfferError::TooLarge)?;
            if total > MAX_BATCH_BYTES {
                return Err(OfferError::TooLarge);
            }
        }
        Ok(())
    }
}
