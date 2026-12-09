//! Developer-only bounded mip-cache planning and construction.
use super::{Images, mipmap};
use std::sync::Arc;
use vello_cpu::{ImageSource, Pixmap};

impl Images {
    // Explicit strategy parameter prevents env-dependence in deterministic tests.
    #[cfg(any(test, not(feature = "installed")))]
    pub(super) fn mip_source_with_strategy(
        &mut self, id: u64, original: &ImageSource, level: u8,
        budget: usize, reclaim_old: bool, direct_l2: bool,
    ) -> Option<ImageSource> {
        let ImageSource::Pixmap(base) = original else { return None };
        if level == 0 || level > mipmap::MAX_LEVELS
            || base.width() == 0 || base.height() == 0
            || usize::from(base.width()) * usize::from(base.height()) > mipmap::MAX_PIXELS
        {
            return None;
        }
        #[cfg(not(feature = "installed"))]
        self.record_mip_request(id, base);
        // A warmed final level is the common scrolling case. Avoid scanning
        // the budget and walking intermediate mip levels just to reuse it.
        if let Some((cached, last)) = self.mips.get_mut(&(id, level)) {
            *last = self.frame;
            #[cfg(not(feature = "installed"))]
            {
                self.diag.final_hits += 1;
            }
            return Some(ImageSource::Pixmap(Arc::clone(cached)));
        }
        // The optional cold direct L2 path reserves no unused L1.
        // If L1 already exists, retain the original incremental algorithm.
        let direct_cold_l2 = direct_l2 && level == 2
            && !self.mips.contains_key(&(id, 1));
        let (used_bytes, new_bytes) = self.reserve_sizes(id, base, level, direct_cold_l2)?;
        let eviction = self.plan_mip_eviction(id, used_bytes, new_bytes, budget, reclaim_old)?;
        self.apply_mip_eviction(eviction);

        self.build_mip_levels(id, base, level, direct_cold_l2)
    }

    #[cfg(not(feature = "installed"))]
    fn record_mip_request(&mut self, id: u64, base: &Pixmap) {
        self.diag.requests += 1;
        // Count distinct source images actually used by the sampler,
        // not just filenames enumerated in a benchmark note. Enabled
        // only for multisource diagnostic runs.
        static DISTINCT: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
        if *DISTINCT.get_or_init(|| std::env::var("AKULA_EXPERIMENTAL_IMAGE_DISTINCT_PROOF").ok().as_deref() == Some("1"))
            && self.diag.distinct_requested_ids.insert(id)
        {
            // Do not equate fresh runtime IDs with distinct image bytes.
            // Fingerprint the first/middle/last *decoded* RGBA scanline
            // once per ID. The seeded fixture has unique first-row RGBA
            // values for every PNG, so this is an independent contents
            // witness. Hashing the whole 4.3MiB source during a measured
            // frame would substantially perturb CPU p95.
            let row_bytes = usize::from(base.width()) * 4;
            let height = usize::from(base.height());
            let raw = base.data_as_u8_slice();
            if row_bytes > 0 && height > 0 && raw.len() >= row_bytes * height {
                let mut fingerprint = blake3::Hasher::new();
                fingerprint.update(&base.width().to_le_bytes());
                fingerprint.update(&base.height().to_le_bytes());
                for row in [0, height / 2, height - 1] {
                    let offset = row * row_bytes;
                    fingerprint.update(&raw[offset..offset + row_bytes]);
                }
                let digest = fingerprint.finalize();
                if std::env::var("AKULA_EXPERIMENTAL_IMAGE_RESOLVE_PROOF")
                    .ok().as_deref() == Some("1")
                {
                    // This proves requested pixel content for this blob
                    // ID. A separate converter 'used' result proves that
                    // a mip was successfully returned for rasterization.
                    eprintln!("AKULA_IMAGE_MIP_CONTENT image_id={id} fingerprint={digest}");
                }
                self.diag.distinct_sampled_pixel_fingerprints.insert(digest);
            }
        }
    }

    fn reserve_sizes(&self, id: u64, base: &Pixmap, level: u8, direct_cold_l2: bool) -> Option<(usize, usize)> {
        let used_bytes: usize = self.mips.values()
            .map(|(mip, _)| usize::from(mip.width()) * usize::from(mip.height()) * 4)
            .sum();
        let (mut width, mut height) = (usize::from(base.width()), usize::from(base.height()));
        let mut new_bytes = 0usize;
        for current in 1..=level {
            if width == 1 && height == 1 { return None; }
            width = width.div_ceil(2);
            height = height.div_ceil(2);
            if !(direct_cold_l2 && current == 1)
                && !self.mips.contains_key(&(id, current))
            {
                new_bytes = new_bytes.saturating_add(width * height * 4);
            }
        }
        Some((used_bytes, new_bytes))
    }

    fn plan_mip_eviction(&self, id: u64, used_bytes: usize, new_bytes: usize, budget: usize, reclaim_old: bool) -> Option<Vec<(u64, u8)>> {
        // In long-lived mode, evict only LRU levels belonging to OTHER
        // sources. Never remove an intermediate level that was counted as
        // present when reserving this request's memory. Decide all removals
        // before mutating the cache: failed reservations stay atomic.
        let mut eviction = Vec::new();
        if used_bytes.saturating_add(new_bytes) > budget {
            if !reclaim_old || new_bytes > budget { return None; }
            let mut lru: Vec<_> = self.mips.iter()
                .filter(|((image_id, _), _)| *image_id != id)
                .map(|(&key, (pixmap, last))| {
                    (key, *last, usize::from(pixmap.width()) * usize::from(pixmap.height()) * 4)
                })
                .collect();
            lru.sort_unstable_by_key(|&(_, last, _)| last);
            let mut freed_bytes = 0usize;
            for (key, _, bytes) in lru {
                if used_bytes.saturating_sub(freed_bytes).saturating_add(new_bytes) <= budget {
                    break;
                }
                freed_bytes = freed_bytes.saturating_add(bytes);
                eviction.push(key);
            }
            if used_bytes.saturating_sub(freed_bytes).saturating_add(new_bytes) > budget {
                return None;
            }
        }
        Some(eviction)
    }

    fn apply_mip_eviction(&mut self, eviction: Vec<(u64, u8)>) {
        for key in eviction {
            if self.mips.remove(&key).is_some() {
                #[cfg(not(feature = "installed"))]
                {
                    self.diag.evicted += 1;
                }
            }
        }
    }

    fn build_mip_levels(&mut self, id: u64, base: &Arc<Pixmap>, level: u8, direct_cold_l2: bool) -> Option<ImageSource> {
        // The L2-only reduction is byte-identical to two rounded box passes,
        // but writes only the final level. Missing L1 is built lazily on zoom.
        if direct_cold_l2 {
            #[cfg(not(feature = "installed"))]
            let started = std::time::Instant::now();
            let next = Arc::new(mipmap::direct_l2_packed(base)?);
            #[cfg(not(feature = "installed"))]
            {
                self.diag.generated += 1;
                self.diag.generated_pixels += u64::from(next.width()) * u64::from(next.height());
                self.diag.build_nanos += started.elapsed().as_nanos();
            }
            self.mips.insert((id, 2), (Arc::clone(&next), self.frame));
            return Some(ImageSource::Pixmap(next));
        }
        let mut previous = Arc::clone(base);
        let frame = self.frame;
        for current in 1..=level {
            if let Some((cached, last)) = self.mips.get_mut(&(id, current)) {
                *last = frame;
                previous = Arc::clone(cached);
                continue;
            }
            #[cfg(not(feature = "installed"))]
            let started = std::time::Instant::now();
            let next = Arc::new(mipmap::half(&previous)?);
            #[cfg(not(feature = "installed"))]
            {
                self.diag.generated += 1;
                self.diag.generated_pixels += u64::from(next.width()) * u64::from(next.height());
                self.diag.build_nanos += started.elapsed().as_nanos();
            }
            self.mips.insert((id, current), (Arc::clone(&next), frame));
            previous = next;
        }
        Some(ImageSource::Pixmap(previous))
    }
}
