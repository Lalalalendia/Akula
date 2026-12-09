//! Private multipart phases; durable intent and recovery ordering are retained.
use super::*;
use aws_sdk_s3::error::ProvideErrorMetadata;
use aws_sdk_s3::primitives::ByteStream;
use aws_sdk_s3::types::{CompletedMultipartUpload, CompletedPart};

impl AwsS3ProbeClient {
    pub(super) async fn recover_existing_multipart(&self, journal: &mut S3MultipartJournal, intent: &S3MultipartIntent) -> Result<S3MultipartOutcome, S3MultipartError> {
        let saved = journal.begin(intent)?; // detect identity collision
        debug_assert!(!saved);
        if let Some(status) = journal.status(intent.operation_id)? {
            if status.phase == S3MultipartPhase::Verified {
                // A previous SQLite receipt is not proof the provider
                // still retains the immutable bytes. Verify even a
                // finished operation after restart or lost remote data.
                let observed = self.verify_blob(intent).await
                    .map_err(|_| S3MultipartError::RecoveryRequired)?;
                if status.verified_etag.as_deref() != Some(observed.etag.as_str()) {
                    return Err(S3MultipartError::RecoveryRequired);
                }
                return Ok(S3MultipartOutcome::AlreadyVerified);
            }
        }
        // An earlier call might have completed before losing its ACK.
        // Remote absence or an inaccessible response REQUIRES review,
        // never a second create/multipart from the same operation id.
        match self.verify_blob(intent).await {
            Ok(remote) => {
                journal.mark_verified(intent.operation_id, &remote.etag)?;
                Ok(S3MultipartOutcome::RecoveredVerified)
            }
            Err(_) => Err(S3MultipartError::RecoveryRequired),
        }
    }

    pub(super) async fn upload_small_verified<R: Read + Seek>(&self, journal: &mut S3MultipartJournal, intent: &S3MultipartIntent, source: &mut R) -> Result<S3MultipartOutcome, S3MultipartError> {
        journal.mark_finalizing(intent.operation_id, false)?;
        let mut bytes = vec![0_u8; intent.byte_length as usize];
        source.seek(SeekFrom::Start(0))?;
        source.read_exact(&mut bytes)?;
        if blake3::hash(&bytes).to_hex().as_str() != intent.expected_blake3 {
            return Err(S3MultipartError::SourceChanged);
        }
        // Both successful and ambiguous PUTs require independent readback.
        let _write = self.put_conditionally(
            &intent.blob_key, &bytes, S3PutCondition::IfAbsent,
        ).await;
        let remote = self.verify_blob(intent).await?;
        journal.mark_verified(intent.operation_id, &remote.etag)?;
        Ok(S3MultipartOutcome::UploadedVerified)
    }

    pub(super) async fn start_verified_multipart(&self, journal: &mut S3MultipartJournal, intent: &S3MultipartIntent) -> Result<String, S3MultipartError> {
        let created = self.client.create_multipart_upload()
            .bucket(&self.bucket).key(&intent.blob_key).send().await
            .map_err(|e| classify(e.as_service_error().and_then(|v| v.code())))?;
        let upload_id = created.upload_id()
            .filter(|id| !id.is_empty())
            .ok_or(S3MultipartError::RecoveryRequired)?
            .to_owned();
        // A process crash between remote creation and this SQLite write may
        // leave an orphan MPU; bucket abort-incomplete lifecycle is required.
        if let Err(error) = journal.mark_started(intent.operation_id, &upload_id) {
            // The server session exists, but the durable SQLite checkpoint
            // failed. We still have the UploadId in memory: abort it now.
            // A failed abort remains subject to the bucket MPU lifecycle gate.
            if self.client.abort_multipart_upload()
                .bucket(&self.bucket).key(&intent.blob_key)
                .upload_id(&upload_id).send().await.is_ok()
            {
                // If SQLite remains writable, release this failed transfer
                // without granting any upload or baseline confirmation.
                let _ = journal.mark_unstarted_aborted(intent.operation_id);
            }
            return Err(error);
        }
        Ok(upload_id)
    }

    pub(super) async fn send_verified_multipart_parts<R: Read + Seek>(&self, journal: &mut S3MultipartJournal, intent: &S3MultipartIntent, source: &mut R, upload_id: &str) -> Result<Vec<CompletedPart>, S3MultipartError> {
        if let Err(error) = source.seek(SeekFrom::Start(0)) {
            // A source can fail to rewind after preflight. Never leave a
            // successfully journaled session running without a best-effort
            // abort. No published S3 blob or local vault file is removed.
            self.abort_unfinished(
                journal, intent.operation_id, &intent.blob_key, upload_id,
            ).await;
            return Err(S3MultipartError::Source(error));
        }

        let mut remaining = intent.byte_length;
        let mut parts = Vec::new();
        let mut sent_hasher = blake3::Hasher::new();
        let mut part_number = 1_i32;
        while remaining > 0 {
            let this_len = remaining.min(PART_BYTES as u64) as usize;
            let mut bytes = vec![0_u8; this_len];
            if let Err(error) = source.read_exact(&mut bytes) {
                self.abort_unfinished(journal, intent.operation_id, &intent.blob_key, upload_id).await;
                return Err(S3MultipartError::Source(error));
            }
            sent_hasher.update(&bytes);
            let etag = self.send_verified_multipart_part(journal, intent, upload_id, part_number, bytes).await?;
            parts.push(CompletedPart::builder().part_number(part_number).e_tag(etag).build());
            remaining -= this_len as u64;
            part_number += 1;
        }
        if sent_hasher.finalize().to_hex().as_str() != intent.expected_blake3 {
            self.abort_unfinished(journal, intent.operation_id, &intent.blob_key, upload_id).await;
            return Err(S3MultipartError::SourceChanged);
        }

        Ok(parts)
    }

    async fn send_verified_multipart_part(&self, journal: &mut S3MultipartJournal, intent: &S3MultipartIntent, upload_id: &str, part_number: i32, bytes: Vec<u8>) -> Result<String, S3MultipartError> {
        let sent = self.client.upload_part()
            .bucket(&self.bucket).key(&intent.blob_key)
            .upload_id(upload_id).part_number(part_number)
            .body(ByteStream::from(bytes)).send().await;
        let result = match sent {
            Ok(result) => result,
            Err(error) => {
                self.abort_unfinished(journal, intent.operation_id, &intent.blob_key, upload_id).await;
                return Err(classify(error.as_service_error().and_then(|v| v.code())).into());
            }
        };
        let etag = match result.e_tag().filter(|s| !s.is_empty()) {
            Some(etag) => etag.to_owned(),
            None => {
                self.abort_unfinished(journal, intent.operation_id, &intent.blob_key, upload_id).await;
                return Err(S3MultipartError::RecoveryRequired);
            }
        };
        if let Err(error) = journal.record_part(intent.operation_id, part_number, &etag) {
            self.abort_unfinished(journal, intent.operation_id, &intent.blob_key, upload_id).await;
            return Err(error);
        }
        Ok(etag)
    }

    pub(super) async fn finish_verified_multipart(&self, journal: &mut S3MultipartJournal, intent: &S3MultipartIntent, upload_id: &str, parts: Vec<CompletedPart>) -> Result<S3MultipartOutcome, S3MultipartError> {
        // The server MUST enforce atomic create-if-absent at COMPLETE, not
        // HEAD-before-COMPLETE. Never retry a lost completion ACK blindly.
        if let Err(error) = journal.mark_finalizing(intent.operation_id, true) {
            // We have not called Complete: the MPU can still be aborted.
            // Never publish after failing to durably record Finalizing.
            self.abort_unfinished(
                journal, intent.operation_id, &intent.blob_key, upload_id,
            ).await;
            return Err(error);
        }
        let completed = CompletedMultipartUpload::builder().set_parts(Some(parts)).build();
        let _completion = self.client.complete_multipart_upload()
            .bucket(&self.bucket).key(&intent.blob_key).upload_id(upload_id)
            .multipart_upload(completed).if_none_match("*").send().await;

        // On 409/412, transport loss or even an apparently successful result:
        // full stream readback and ETag stability decide, not the SDK receipt.
        let remote = self.verify_blob(intent).await?;
        journal.mark_verified(intent.operation_id, &remote.etag)?;
        Ok(S3MultipartOutcome::UploadedVerified)
    }
}
