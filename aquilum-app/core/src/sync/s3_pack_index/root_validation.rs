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
