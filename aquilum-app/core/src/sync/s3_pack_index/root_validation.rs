//! Exact V2 root-index shape and shard totals.
use super::*;

impl S3PackIndexRootV2 {
    pub(super) fn check(&self, ns: &S3Keyspace) -> Result<(), S3PackIndexV2Error> {
        if self.schema != SCHEMA_V2 {
            return Err(S3PackIndexV2Error::UnsupportedSchema);
        }
        if self.vault_id != ns.vault_id() {
            return Err(S3PackIndexV2Error::ForeignVault);
        }
        if self.generation == 0
            || self.index_id == self.manifest_id
            || !is_blake3(&self.manifest_blake3)
            || self.shards.is_empty()
            || self.shards.len() > MAX_PACK_V2_SHARDS
            || self.total_revisions == 0
            || self.total_revisions as usize > MAX_TOTAL_REVISIONS
        {
            return Err(S3PackIndexV2Error::InvalidIndex);
        }
        self.check_shards()
    }

    fn check_shards(&self) -> Result<(), S3PackIndexV2Error> {
        let mut ids = BTreeSet::new();
        let mut total_revisions = 0_u32;
        let mut total_packs = 0_u32;
        for shard in &self.shards {
            if shard.shard_id == self.index_id
                || shard.shard_id == self.manifest_id
                || !ids.insert(shard.shard_id)
                || !is_blake3(&shard.shard_blake3)
                || shard.pack_count == 0
                || shard.pack_count as usize > MAX_PACK_V2_PACKS_PER_SHARD
                || shard.revision_count == 0
                || shard.revision_count as usize >
                    MAX_PACK_V2_PACKS_PER_SHARD * MAX_PACK_V2_MEMBERS_PER_PACK
            {
                return Err(S3PackIndexV2Error::InvalidShard);
            }
            total_packs += u32::from(shard.pack_count);
            total_revisions += u32::from(shard.revision_count);
        }
        if total_revisions != self.total_revisions
            || total_packs != u32::from(self.total_packs)
        {
            return Err(S3PackIndexV2Error::InvalidIndex);
        }
        Ok(())
    }
}

impl S3PackIndexRootV2 {
    pub(super) fn verify_complete_head(&self, ns: &S3Keyspace, head: &S3PackedHeadV2, manifest: &S3ManifestV1) -> Result<(), S3PackIndexV2Error> {
        if head.index_id != self.index_id
            || head.index_blake3 != self.digest(ns)?
            || head.manifest_id != self.manifest_id
            || head.manifest_blake3 != self.manifest_blake3
            || head.generation != self.generation
            || manifest.manifest_id != self.manifest_id
            || manifest.generation != self.generation
            || manifest.digest(ns).map_err(|_| S3PackIndexV2Error::InvalidIndex)?
                != self.manifest_blake3
        {
            return Err(S3PackIndexV2Error::IntegrityMismatch);
        }
        Ok(())
    }

    pub(super) fn complete_index_maps<'a>(&self, manifest: &S3ManifestV1, trusted_revisions: &[S3RevisionRefV1], shard_bytes: &'a [(OperationId, Vec<u8>)]) -> Result<(BTreeMap<RevisionId, S3RevisionRefV1>, BTreeMap<OperationId, &'a [u8]>), S3PackIndexV2Error> {
        let mut reference_map = BTreeMap::new();
        for record in trusted_revisions {
            if reference_map.insert(record.revision_id, record.clone()).is_some() {
                return Err(S3PackIndexV2Error::IncompleteCoverage);
            }
        }
        if reference_map.len() != self.total_revisions as usize
            || reference_map.len() != manifest.total_revisions as usize
            || shard_bytes.len() != self.shards.len()
        {
            return Err(S3PackIndexV2Error::IncompleteCoverage);
        }
        let mut shard_map = BTreeMap::new();
        for (id, bytes) in shard_bytes {
            if shard_map.insert(*id, bytes.as_slice()).is_some() {
                return Err(S3PackIndexV2Error::InvalidShard);
            }
        }
        Ok((reference_map, shard_map))
    }

    pub(super) fn collect_complete_index_members(&self, ns: &S3Keyspace, shard_map: &BTreeMap<OperationId, &[u8]>) -> Result<BTreeMap<RevisionId,S3RevisionRefV1>, S3PackIndexV2Error> {
        let mut found = BTreeMap::new();
        let mut pack_hashes = BTreeSet::new();
        for shard_ref in &self.shards {
            let bytes = shard_map.get(&shard_ref.shard_id)
                .ok_or(S3PackIndexV2Error::IncompleteCoverage)?;
            if blake3_hex(bytes) != shard_ref.shard_blake3 {
                return Err(S3PackIndexV2Error::IntegrityMismatch);
            }
            let shard = S3PackIndexShardV2::decode(ns, shard_ref.shard_id, bytes)?;
            let verified_ref = shard.reference(ns)?;
            if verified_ref != *shard_ref {
                return Err(S3PackIndexV2Error::InvalidShard);
            }
            collect_unique_pack_members(&shard, &mut found, &mut pack_hashes)?;
        }
        Ok(found)
    }
}

fn collect_unique_pack_members(shard: &S3PackIndexShardV2, found: &mut BTreeMap<RevisionId, S3RevisionRefV1>, pack_hashes: &mut BTreeSet<String>) -> Result<(), S3PackIndexV2Error> {
    for pack in &shard.packs {
        if !pack_hashes.insert(pack.pack_blake3.clone()) {
            return Err(S3PackIndexV2Error::InvalidPack);
        }
        for member in &pack.members {
            if found.insert(
                member.reference.revision_id,
                member.reference.clone(),
            ).is_some() {
                return Err(S3PackIndexV2Error::InvalidMember);
            }
        }
    }
    Ok(())
}
