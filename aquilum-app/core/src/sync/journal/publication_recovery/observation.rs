//! Read-only native observation and durable publication review journal operations.
use super::*;

impl SqliteSyncJournal {
    /// Durable once-only REPORT after native Unix publication, never a safe
    /// replay token. Caller must keep the Core File Gate and already have
    /// checked the OS file/parent IDs plus successful parent-directory fsync.
    /// An interrupted process prior to the SQLite transaction remains HOLD.
    #[cfg(unix)]
    pub(crate) fn record_native_local_publication_observation_once(
        &self,
        obs: &NativeLocalPublicationObservation,
    ) -> JournalResult<()> {
        validate_native_observation_shape(obs)?;
        self.require_staged_native_observation(obs)?;
        let claim = self
            .local_publication_review_queue()?
            .into_iter()
            .find(|row| row.operation_id == obs.operation_id)
            .ok_or(JournalError::InvalidTransition)?;
        if claim.vault_id != obs.vault_id
            || claim.path != obs.path
            || claim.expected_content_hash != obs.expected_content_hash
        {
            return Err(JournalError::CorruptedRecord);
        }
        let payload = serde_json::to_vec(obs)?;
        let digest = blake3::hash(&payload).to_hex().to_string();
        let n = self.connection.execute(
            "INSERT OR IGNORE INTO sync_local_native_publication_observations
             (operation_id,observation_json,observation_digest)
             SELECT ?1,?2,?3 FROM sync_operations AS op
             JOIN sync_local_publication_attempts AS claim
               ON op.operation_id = claim.operation_id
             WHERE op.operation_id = ?1 AND op.phase = 1
               AND op.staged_hash = ?4 AND claim.expected_hash = ?4
               AND claim.vault_id = ?5 AND claim.relative_path = ?6",
            params![
                obs.operation_id.to_string(),
                payload,
                digest,
                &obs.expected_content_hash,
                obs.vault_id.to_string(),
                obs.path.as_str()
            ],
        )?;
        if n != 1 {
            return Err(JournalError::NativePublicationObservationAlreadyRecorded);
        }
        if self
            .read_native_local_publication_observation(obs.operation_id)?
            .as_ref()
            != Some(obs)
        {
            return Err(JournalError::CorruptedRecord);
        }
        Ok(())
    }

    #[cfg(unix)]
    fn require_staged_native_observation(&self, obs: &NativeLocalPublicationObservation) -> JournalResult<()> {
        let record = self
            .get(obs.operation_id)?
            .ok_or(JournalError::MissingOperation)?;
        if record.phase != JournalPhase::Staged
            || record.intent.action != JournalAction::StageDownload
            || record.intent.remote_guard.is_some()
            || record.intent.expected_baseline.is_some()
            || record.intent.vault_id != obs.vault_id
            || record.intent.path != obs.path
            || record.intent.expected_content_hash != obs.expected_content_hash
            || record.staged_hash.as_deref() != Some(obs.expected_content_hash.as_str())
            || self
                .baseline(obs.vault_id, record.intent.document_id)?
                .is_some()
        {
            return Err(JournalError::InvalidTransition);
        }
        Ok(())
    }

    /// Informational, corruption-checked read; even a verified observation
    /// cannot authorize local mutation, lost-ACK replay, or sync baseline.
    pub(crate) fn read_native_local_publication_observation(
        &self,
        operation: OperationId,
    ) -> JournalResult<Option<NativeLocalPublicationObservation>> {
        let row: Option<(Vec<u8>, String)> = self
            .connection
            .query_row(
                "SELECT observation_json,observation_digest
             FROM sync_local_native_publication_observations WHERE operation_id = ?1",
                [operation.to_string()],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .optional()?;
        let Some((bytes, digest)) = row else {
            return Ok(None);
        };
        if digest != blake3::hash(&bytes).to_hex().as_str() {
            return Err(JournalError::CorruptedRecord);
        }
        let obs: NativeLocalPublicationObservation =
            serde_json::from_slice(&bytes).map_err(|_| JournalError::CorruptedRecord)?;
        let rec = self.get(operation)?.ok_or(JournalError::CorruptedRecord)?;
        validate_native_observation_readback(&obs, operation, &rec)?;
        let claim = self
            .local_publication_review_queue()?
            .into_iter()
            .find(|row| row.operation_id == operation)
            .ok_or(JournalError::CorruptedRecord)?;
        if claim.vault_id != obs.vault_id
            || claim.path != obs.path
            || claim.expected_content_hash != obs.expected_content_hash
        {
            return Err(JournalError::CorruptedRecord);
        }
        Ok(Some(obs))
    }

    /// Persisted recovery/quarantine *queue*, not a cleanup executor.
    /// Treat every returned entry as requiring human/host investigation.
    /// In particular, a missing stage or a same-hash destination is NOT
    /// proof a lost acknowledgment was safe to replay or commit.
    /// Cheap, bounded-dashboard preflight: decline to enumerate an enormous
    /// or unexpectedly populated journal in a synchronous Settings render.
    pub(crate) fn local_publication_count(&self) -> JournalResult<u64> {
        let count: i64 = self.connection.query_row(
            "SELECT COUNT(*) FROM sync_local_publication_attempts",
            [],
            |row| row.get(0),
        )?;
        u64::try_from(count).map_err(|_| JournalError::CorruptedRecord)
    }

    pub fn local_publication_review_queue(&self) -> JournalResult<Vec<LocalPublicationReview>> {
        let mut stmt = self.connection.prepare(
            "SELECT operation_id, vault_id, path_collision_key, relative_path,
                    expected_hash, intent_digest
             FROM sync_local_publication_attempts
             ORDER BY vault_id, path_collision_key, operation_id",
        )?;
        let rows = stmt.query_map([], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, String>(2)?,
                row.get::<_, String>(3)?,
                row.get::<_, String>(4)?,
                row.get::<_, String>(5)?,
            ))
        })?;
        let mut result = Vec::new();
        for row in rows {
            result.push(self.decode_publication_review_row(row?)?);
        }
        Ok(result)
    }
    fn decode_publication_review_row(&self, row: (String, String, String, String, String, String)) -> JournalResult<LocalPublicationReview> {
        let (raw_id, raw_vault, key, raw_path, hash, digest) = row;
        let id: OperationId = raw_id.parse().map_err(|_| JournalError::CorruptedRecord)?;
        let stored_vault: VaultId = raw_vault
            .parse()
            .map_err(|_| JournalError::CorruptedRecord)?;
        let record = self.get(id)?.ok_or(JournalError::CorruptedRecord)?;
        let parsed_path =
            SyncRelativePath::parse(&raw_path).map_err(|_| JournalError::CorruptedRecord)?;
        if record.intent.vault_id != stored_vault
            || record.intent.path != parsed_path
            || record.intent.path.as_str() != raw_path
            || record.intent.path.collision_key() != key
            || record.intent.expected_content_hash != hash
            || blake3::hash(&serde_json::to_vec(&record.intent)?)
                .to_hex()
                .as_str()
                != digest
            || record.intent.action != JournalAction::StageDownload
            || record.phase != JournalPhase::Staged
        {
            return Err(JournalError::CorruptedRecord);
        }
        Ok(LocalPublicationReview {
            operation_id: id,
            vault_id: stored_vault,
            path: parsed_path,
            expected_content_hash: hash,
        })
    }
}

#[cfg(unix)]
fn validate_native_observation_shape(obs: &NativeLocalPublicationObservation) -> JournalResult<()> {
    if obs.parent.device == 0
        || obs.parent.file == 0
        || obs.final_file.device == 0
        || obs.final_file.file == 0
        || obs.byte_length > 32 * 1024 * 1024
        || obs.expected_content_hash.len() != 64
    {
        return Err(JournalError::InvalidTransition);
    }
    Ok(())
}

fn validate_native_observation_readback(obs: &NativeLocalPublicationObservation, operation: OperationId, rec: &JournalRecord) -> JournalResult<()> {
    if obs.operation_id != operation
        || rec.phase != JournalPhase::Staged
        || rec.intent.action != JournalAction::StageDownload
        || rec.intent.vault_id != obs.vault_id
        || rec.intent.path != obs.path
        || rec.intent.expected_content_hash != obs.expected_content_hash
        || rec.staged_hash.as_deref() != Some(obs.expected_content_hash.as_str())
        || obs.parent.device == 0
        || obs.parent.file == 0
        || obs.final_file.device == 0
        || obs.final_file.file == 0
        || obs.byte_length > 32 * 1024 * 1024
    {
        return Err(JournalError::CorruptedRecord);
    }
    Ok(())
}
