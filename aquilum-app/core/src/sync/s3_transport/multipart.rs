//! SYNC-05c: opt-in immutable S3 multipart transport and durable transfer receipts.
//!
//! This module cannot publish a manifest or advance the user document baseline.
//! The reader must be an already-authorized, stable, app-private staging handle,
//! not an arbitrarily opened vault path. All network I/O runs in a Core worker.
//! Incomplete multipart uploads require explicit review/lifecycle cleanup;
//! neither remote objects nor local vault files are deleted here.

mod upload_steps;

use super::{classify, AwsS3ProbeClient, S3ObservedObject, S3PutCondition, S3TransportError};
use crate::sync::OperationId;
use aws_sdk_s3::error::ProvideErrorMetadata;
#[cfg(test)]
use aws_sdk_s3::primitives::ByteStream;
#[cfg(test)]
use aws_sdk_s3::types::{CompletedMultipartUpload, CompletedPart};
use rusqlite::{params, Connection, OptionalExtension};
use std::io::{Read, Seek, SeekFrom};
use std::path::Path;

const PART_BYTES: usize = 8 * 1024 * 1024;
const READ_BUFFER_BYTES: usize = 128 * 1024;
const MAX_PARTS: u64 = 10_000;
const MAX_BLOB_BYTES: u64 = PART_BYTES as u64 * MAX_PARTS;
const SMALL_PUT_BYTES: u64 = 1024 * 1024;

#[derive(Debug)]
pub enum S3MultipartError {
    InvalidIntent,
    ContentMismatch,
    SourceChanged,
    ObjectTooLarge,
    IntentCollision,
    RecoveryRequired,
    InvalidTransition,
    Sqlite(rusqlite::Error),
    Source(std::io::Error),
    Transport(S3TransportError),
}

impl From<rusqlite::Error> for S3MultipartError {
    fn from(error: rusqlite::Error) -> Self { Self::Sqlite(error) }
}
impl From<std::io::Error> for S3MultipartError {
    fn from(error: std::io::Error) -> Self { Self::Source(error) }
}
impl From<S3TransportError> for S3MultipartError {
    fn from(error: S3TransportError) -> Self { Self::Transport(error) }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct S3MultipartIntent {
    pub operation_id: OperationId,
    /// Must be the content-addressed blob key in this client's vault.
    pub blob_key: String,
    pub expected_blake3: String,
    pub byte_length: u64,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum S3MultipartPhase {
    Prepared,
    Uploading,
    Finalizing,
    Verified,
    Aborted,
}

impl S3MultipartPhase {
    fn from_db(value: i64) -> Result<Self, S3MultipartError> {
        match value {
            0 => Ok(Self::Prepared),
            1 => Ok(Self::Uploading),
            2 => Ok(Self::Finalizing),
            3 => Ok(Self::Verified),
            4 => Ok(Self::Aborted),
            _ => Err(S3MultipartError::InvalidTransition),
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct S3MultipartStatus {
    pub phase: S3MultipartPhase,
    pub upload_id: Option<String>,
    pub completed_parts: u32,
    pub verified_etag: Option<String>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum S3MultipartOutcome {
    UploadedVerified,
    RecoveredVerified,
    AlreadyVerified,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct S3StreamDigest {
    pub object: S3ObservedObject,
    pub blake3: String,
}

/// App-private SQLite file (separate from the existing document baseline DB).
/// The caller supplies an app-data path; do not put this DB inside a vault.
/// Journaling an intent is a durable PRECONDITION, never a successful remote ACK.
pub struct S3MultipartJournal {
    db: Connection,
}

impl S3MultipartJournal {
    pub fn open(path: &Path) -> Result<Self, S3MultipartError> {
        let db = Connection::open(path)?;
        db.execute_batch(
            "PRAGMA journal_mode = WAL;
             PRAGMA synchronous = FULL;
             PRAGMA busy_timeout = 5000;
             PRAGMA foreign_keys = ON;
             CREATE TABLE IF NOT EXISTS s3_multipart_uploads (
                 operation_id TEXT PRIMARY KEY,
                 blob_key TEXT NOT NULL,
                 expected_hash TEXT NOT NULL,
                 byte_length INTEGER NOT NULL,
                 phase INTEGER NOT NULL CHECK(phase BETWEEN 0 AND 4),
                 upload_id TEXT,
                 verified_etag TEXT
             );
             CREATE UNIQUE INDEX IF NOT EXISTS one_active_s3_blob_upload
                ON s3_multipart_uploads(blob_key) WHERE phase IN (0,1,2);
             CREATE TABLE IF NOT EXISTS s3_multipart_parts (
                 operation_id TEXT NOT NULL REFERENCES s3_multipart_uploads(operation_id),
                 part_number INTEGER NOT NULL CHECK(part_number BETWEEN 1 AND 10000),
                 etag TEXT NOT NULL,
                 PRIMARY KEY (operation_id, part_number)
             );",
        )?;
        Ok(Self { db })
    }

    pub fn status(&self, id: OperationId) -> Result<Option<S3MultipartStatus>, S3MultipartError> {
        let row = self.db.query_row(
            "SELECT phase, upload_id, verified_etag
             FROM s3_multipart_uploads WHERE operation_id = ?1",
            params![id.to_string()],
            |row| Ok((row.get::<_, i64>(0)?, row.get::<_, Option<String>>(1)?,
                row.get::<_, Option<String>>(2)?)),
        ).optional()?;
        let Some((phase, upload_id, verified_etag)) = row else { return Ok(None); };
        let part_count: i64 = self.db.query_row(
            "SELECT COUNT(*) FROM s3_multipart_parts WHERE operation_id = ?1",
            params![id.to_string()], |row| row.get(0),
        )?;
        Ok(Some(S3MultipartStatus {
            phase: S3MultipartPhase::from_db(phase)?,
            upload_id,
            completed_parts: u32::try_from(part_count)
                .map_err(|_| S3MultipartError::InvalidTransition)?,
            verified_etag,
        }))
    }

    /// Returns true only for a newly persisted operation. Replays never
    /// start a second PUT or multipart session without remote inspection.
    fn begin(&mut self, intent: &S3MultipartIntent) -> Result<bool, S3MultipartError> {
        let transaction = self.db.transaction()?;
        let prior = transaction.query_row(
            "SELECT blob_key, expected_hash, byte_length
             FROM s3_multipart_uploads WHERE operation_id = ?1",
            params![intent.operation_id.to_string()],
            |row| Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?,
                row.get::<_, i64>(2)?)),
        ).optional()?;
        if let Some((key, hash, len)) = prior {
            if key != intent.blob_key || hash != intent.expected_blake3
                || len != intent.byte_length as i64
            {
                return Err(S3MultipartError::IntentCollision);
            }
            transaction.commit()?;
            return Ok(false);
        }
        // The UNIQUE remote key also blocks competing local operations.
        let inserted = transaction.execute(
            "INSERT OR IGNORE INTO s3_multipart_uploads
             (operation_id, blob_key, expected_hash, byte_length, phase)
             VALUES (?1, ?2, ?3, ?4, 0)",
            params![intent.operation_id.to_string(), &intent.blob_key,
                &intent.expected_blake3, intent.byte_length as i64],
        )?;
        if inserted != 1 { return Err(S3MultipartError::IntentCollision); }
        transaction.commit()?;
        Ok(true)
    }

    fn mark_started(&mut self, id: OperationId, upload_id: &str)
        -> Result<(), S3MultipartError>
    {
        if upload_id.is_empty() { return Err(S3MultipartError::InvalidTransition); }
        self.transition(id, 0, 1, Some(upload_id))
    }

    fn record_part(&mut self, id: OperationId, number: i32, etag: &str)
        -> Result<(), S3MultipartError>
    {
        if !(1..=10_000).contains(&number) || etag.is_empty() {
            return Err(S3MultipartError::InvalidTransition);
        }
        if self.status(id)?.is_none_or(|s| s.phase != S3MultipartPhase::Uploading) {
            return Err(S3MultipartError::InvalidTransition);
        }
        self.db.execute(
            "INSERT INTO s3_multipart_parts(operation_id,part_number,etag)
             VALUES (?1,?2,?3)",
            params![id.to_string(), number, etag],
        )?;
        Ok(())
    }

    fn mark_finalizing(&mut self, id: OperationId, multipart: bool)
        -> Result<(), S3MultipartError>
    {
        self.transition(id, if multipart { 1 } else { 0 }, 2, None)
    }

    fn mark_verified(&mut self, id: OperationId, etag: &str)
        -> Result<(), S3MultipartError>
    {
        if etag.is_empty() { return Err(S3MultipartError::InvalidTransition); }
        let changed = self.db.execute(
            "UPDATE s3_multipart_uploads SET phase=3, verified_etag=?2
             WHERE operation_id=?1 AND phase IN (0,1,2,3)",
            params![id.to_string(), etag],
        )?;
        if changed != 1 { return Err(S3MultipartError::InvalidTransition); }
        Ok(())
    }

    fn mark_aborted(&mut self, id: OperationId) -> Result<(), S3MultipartError> {
        self.transition(id, 1, 4, None)
    }

    /// Only used when CreateMultipartUpload returned an ID, persisting the
    /// Uploading phase failed, and S3 confirmed AbortMultipartUpload.
    /// A simple Prepared state alone never authorizes this transition.
    fn mark_unstarted_aborted(&mut self, id: OperationId)
        -> Result<(), S3MultipartError>
    {
        self.transition(id, 0, 4, None)
    }

    fn transition(&mut self, id: OperationId, previous: i64, next: i64,
        upload_id: Option<&str>) -> Result<(), S3MultipartError>
    {
        let changed = self.db.execute(
            "UPDATE s3_multipart_uploads SET phase=?2,
                upload_id=COALESCE(?3,upload_id)
             WHERE operation_id=?1 AND phase=?4",
            params![id.to_string(), next, upload_id, previous],
        )?;
        if changed != 1 { return Err(S3MultipartError::InvalidTransition); }
        Ok(())
    }
}

/// Verify an existing cloud object with fixed memory, regardless of object
/// size. ETag is only a conditional read validator; BLAKE3 is the content proof.
impl AwsS3ProbeClient {
    pub async fn digest_stream_bounded(
        &self, key: &str, max_bytes: u64,
    ) -> Result<S3StreamDigest, S3TransportError> {
        self.checked_key(key)?;
        if max_bytes > MAX_BLOB_BYTES { return Err(S3TransportError::ObjectTooLarge); }
        let before = self.head(key).await?;
        if before.byte_length > max_bytes {
            return Err(S3TransportError::ObjectTooLarge);
        }
        #[cfg(test)]
        self.test_io.get.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let response = self.client.get_object().bucket(&self.bucket).key(key)
            .if_match(&before.etag).send().await
            .map_err(|e| classify(e.as_service_error().and_then(|v| v.code())))?;
        let mut stream = response.body;
        let mut total = 0_u64;
        let mut hasher = blake3::Hasher::new();
        while let Some(chunk) = stream.try_next().await
            .map_err(|_| S3TransportError::Unavailable)?
        {
            total = total.checked_add(chunk.len() as u64)
                .ok_or(S3TransportError::ObjectTooLarge)?;
            if total > max_bytes { return Err(S3TransportError::ObjectTooLarge); }
            hasher.update(&chunk);
        }
        let after = self.head(key).await?;
        if before != after || total != before.byte_length {
            return Err(S3TransportError::ChangedDuringRead);
        }
        #[cfg(test)]
        self.test_io.payload_bytes.fetch_add(total, std::sync::atomic::Ordering::Relaxed);
        Ok(S3StreamDigest {
            object: after,
            blake3: hasher.finalize().to_hex().to_string(),
        })
    }

    async fn verify_blob(&self, intent: &S3MultipartIntent)
        -> Result<S3ObservedObject, S3MultipartError>
    {
        let observed = self.digest_stream_bounded(
            &intent.blob_key, intent.byte_length,
        ).await?;
        if observed.blake3 != intent.expected_blake3
            || observed.object.byte_length != intent.byte_length
        {
            return Err(S3MultipartError::ContentMismatch);
        }
        Ok(observed.object)
    }

    /// Upload only content-addressed immutable blobs. Source must be a stable
    /// app-private read handle, never a path opened inside this transport.
    /// The journal is committed BEFORE any S3 call and never commits a sync
    /// baseline. Recovery only reads back; it does not blindly replay PUT.
    pub async fn upload_immutable_multipart<R: Read + Seek>(
        &self,
        journal: &mut S3MultipartJournal,
        intent: S3MultipartIntent,
        source: &mut R,
    ) -> Result<S3MultipartOutcome, S3MultipartError> {
        self.checked_key(&intent.blob_key)?;
        if intent.byte_length > MAX_BLOB_BYTES {
            return Err(S3MultipartError::ObjectTooLarge);
        }
        if self.keyspace.immutable_blob_key(&intent.expected_blake3).ok()
            .as_deref() != Some(intent.blob_key.as_str())
        {
            return Err(S3MultipartError::InvalidIntent);
        }
        if journal.status(intent.operation_id)?.is_some() {
            return self.recover_existing_multipart(journal, &intent).await;
        }

        // The supplied stream is checked BEFORE the first durable intent/S3
        // mutation. Upload hashing independently rechecks bytes as they leave.
        if hash_source(source, intent.byte_length)? != intent.expected_blake3 {
            return Err(S3MultipartError::ContentMismatch);
        }
        let fresh = journal.begin(&intent)?;
        if !fresh { return Err(S3MultipartError::RecoveryRequired); }

        // Pre-existing exact bytes may be safely reused. HEAD alone is
        // insufficient; read the full object and check its content digest.
        match self.head(&intent.blob_key).await {
            Ok(_) => {
                let remote = self.verify_blob(&intent).await?;
                journal.mark_verified(intent.operation_id, &remote.etag)?;
                return Ok(S3MultipartOutcome::RecoveredVerified);
            }
            Err(S3TransportError::NotFound) => {}
            Err(error) => return Err(error.into()),
        }

        if intent.byte_length <= SMALL_PUT_BYTES {
            return self.upload_small_verified(journal, &intent, source).await;
        }

        let upload_id = self.start_verified_multipart(journal, &intent).await?;
        let parts = self.send_verified_multipart_parts(journal, &intent, source, &upload_id).await?;

        self.finish_verified_multipart(journal, &intent, &upload_id, parts).await
    }

    async fn abort_unfinished(
        &self, journal: &mut S3MultipartJournal, id: OperationId,
        key: &str, upload_id: &str,
    ) {
        // Only abort a session before COMPLETE; it cannot delete a published
        // object. Failed aborts remain in the recovery journal for inspection.
        if self.client.abort_multipart_upload().bucket(&self.bucket)
            .key(key).upload_id(upload_id).send().await.is_ok()
        {
            let _ = journal.mark_aborted(id);
        }
    }
}

/// Hash the actual source handle using fixed memory, checking EOF and rewinding.
fn hash_source<R: Read + Seek>(
    source: &mut R, expected_length: u64,
) -> Result<String, S3MultipartError> {
    if expected_length > MAX_BLOB_BYTES { return Err(S3MultipartError::ObjectTooLarge); }
    source.seek(SeekFrom::Start(0))?;
    let mut hasher = blake3::Hasher::new();
    let mut buffer = [0_u8; READ_BUFFER_BYTES];
    let mut total = 0_u64;
    loop {
        let count = source.read(&mut buffer)?;
        if count == 0 { break; }
        total = total.checked_add(count as u64)
            .ok_or(S3MultipartError::ObjectTooLarge)?;
        if total > expected_length { return Err(S3MultipartError::SourceChanged); }
        hasher.update(&buffer[..count]);
    }
    source.seek(SeekFrom::Start(0))?;
    if total != expected_length { return Err(S3MultipartError::SourceChanged); }
    Ok(hasher.finalize().to_hex().to_string())
}

#[cfg(test)]
mod tests {
    include!("multipart/multipart_tests.rs");
}
