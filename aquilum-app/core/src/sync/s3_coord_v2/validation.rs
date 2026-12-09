//! Bounded envelope and manifest-coverage checks; no publication authority.
use super::*;

impl S3DeltaEnvelopeV2 {
    /// Private inventory comparison; callers require a separate canonical
    /// trust boundary (full pin or SDK-verified immutable shard chain).
    pub(super) fn verify_v1_coverage(
        &self,
        ns: &S3Keyspace,
        previous_head: &S3HeadPointerV1,
        previous_manifest: &S3ManifestV1,
        previous_refs: &[S3RevisionRefV1],
        current_head: &S3HeadPointerV1,
        current_manifest: &S3ManifestV1,
        current_refs: &[S3RevisionRefV1],
    ) -> Result<S3DeltaEnvelopeCoverageV2, S3DeltaEnvelopeV2Error> {
        self.check(ns)?;
        self.check_pointer_lineage(ns, previous_head, current_head)?;
        verify_manifest_lineage(ns, previous_head, previous_manifest, current_head, current_manifest)?;

        checked_inventory(previous_refs, previous_manifest.total_revisions as usize)?;
        checked_inventory(current_refs, current_manifest.total_revisions as usize)?;
        let mut additions = Vec::new();
        let mut older = previous_refs.iter().peekable();
        for entry in current_refs {
            if older.peek().is_some_and(|prior| prior.revision_id < entry.revision_id) {
                return Err(S3DeltaEnvelopeV2Error::MissingPreviousRevision);
            }
            match older.peek() {
                Some(prior) if prior.revision_id == entry.revision_id => {
                    if *prior != entry {
                        return Err(S3DeltaEnvelopeV2Error::RewrittenPreviousRevision);
                    }
                    older.next();
                }
                _ => additions.push(entry.clone()),
            }
        }
        if older.next().is_some() {
            return Err(S3DeltaEnvelopeV2Error::MissingPreviousRevision);
        }
        if additions != self.revisions {
            return Err(S3DeltaEnvelopeV2Error::ChangedRevisionSet);
        }
        Ok(S3DeltaEnvelopeCoverageV2 {
            generation: self.generation,
            added_revision_ids: additions.iter().map(|r| r.revision_id).collect(),
            required_pack_count: self.packs.len(),
            requires_verified_pack_payloads: true,
            requires_full_apply_gate: true,
        })
    }

    pub(super) fn check(&self, ns: &S3Keyspace) -> Result<(), S3DeltaEnvelopeV2Error> {
        if self.schema != SCHEMA {
            return Err(S3DeltaEnvelopeV2Error::UnsupportedSchema);
        }
        if self.vault_id != ns.vault_id() {
            return Err(S3DeltaEnvelopeV2Error::ForeignVault);
        }
        if self.generation < 2
            || self.previous_manifest_id == self.current_manifest_id
            || [&self.previous_manifest_blake3, &self.current_manifest_blake3,
                &self.previous_pointer_blake3, &self.current_pointer_blake3]
                .iter().any(|hash| !is_blake3(hash))
        {
            return Err(S3DeltaEnvelopeV2Error::InvalidAnchor);
        }
        if self.revisions.len() > MAX_DELTA_ENVELOPE_REVISIONS {
            return Err(S3DeltaEnvelopeV2Error::Oversized);
        }
        let mut prior = None;
        for r in &self.revisions {
            if !is_blake3(&r.revision_blake3) {
                return Err(S3DeltaEnvelopeV2Error::InvalidRevision);
            }
            if prior.is_some_and(|id| id >= r.revision_id) {
                return Err(S3DeltaEnvelopeV2Error::DuplicateRevision);
            }
            prior = Some(r.revision_id);
        }
        self.check_pack_coverage()
    }

    fn check_pack_coverage(&self) -> Result<(), S3DeltaEnvelopeV2Error> {
        let mut offset = 0usize;
        let mut hashes = BTreeSet::new();
        for p in &self.packs {
            let count = p.revision_count as usize;
            if p.first_revision_index as usize != offset
                || count == 0 || count > MAX_DELTA_PACK_MEMBERS
                || !is_blake3(&p.pack_blake3)
                || !hashes.insert(&p.pack_blake3)
                || p.byte_length == 0 || p.byte_length > MAX_DELTA_PACK_BYTES
            {
                return Err(S3DeltaEnvelopeV2Error::InvalidPackIndex);
            }
            let end = offset.checked_add(count)
                .ok_or(S3DeltaEnvelopeV2Error::InvalidPackIndex)?;
            let rows = self.revisions.get(offset..end)
                .ok_or(S3DeltaEnvelopeV2Error::InvalidPackIndex)?;
            let mut min = MIN_PACK_HEADER + MIN_PACK_MEMBER_OVERHEAD * count as u64;
            for row in rows {
                min = min.checked_add(row.blob_bytes.unwrap_or(0))
                    .ok_or(S3DeltaEnvelopeV2Error::InvalidPackIndex)?;
            }
            if (p.byte_length as u64) <= min {
                return Err(S3DeltaEnvelopeV2Error::InvalidPackIndex);
            }
            offset = end;
        }
        if offset != self.revisions.len() {
            return Err(S3DeltaEnvelopeV2Error::InvalidPackIndex);
        }
        Ok(())
    }
}

fn verify_manifest_lineage(
    ns: &S3Keyspace,
    previous_head: &S3HeadPointerV1,
    previous_manifest: &S3ManifestV1,
    current_head: &S3HeadPointerV1,
    current_manifest: &S3ManifestV1,
) -> Result<(), S3DeltaEnvelopeV2Error> {
    if previous_manifest.generation != previous_head.generation()
        || current_manifest.generation != current_head.generation()
        || previous_manifest.manifest_id != previous_head.manifest_id()
        || current_manifest.manifest_id != current_head.manifest_id()
        || previous_manifest.digest(ns).map_err(|_| S3DeltaEnvelopeV2Error::InvalidAnchor)?
            != previous_head.manifest_blake3()
        || current_manifest.digest(ns).map_err(|_| S3DeltaEnvelopeV2Error::InvalidAnchor)?
            != current_head.manifest_blake3()
        || !current_manifest.is_successor_of(
            previous_manifest, previous_head.manifest_blake3(),
        )
    {
        return Err(S3DeltaEnvelopeV2Error::MissingAncestry);
    }
    Ok(())
}
