//! Преобразования типов между Masonry/imaging и vello_cpu.

use std::collections::HashMap;
use std::sync::{Arc, Weak};

use masonry::imaging::{ClipRef, Composite, Filter, GeometryRef};
use masonry::kurbo::{Affine, BezPath, Rect, Shape as _, StrokeOpts, stroke};
use masonry::peniko::{Brush, BrushRef, Fill, ImageData};
#[cfg(any(test, not(feature = "installed")))]
use masonry::peniko::{Extend, ImageQuality};
use vello_cpu::filter_effects::{EdgeMode, Filter as VelloFilter, FilterGraph, FilterPrimitive};
use vello_cpu::{Image, ImageSource, PaintType};
#[cfg(any(test, not(feature = "installed")))]
use vello_cpu::Pixmap;

#[cfg(any(test, not(feature = "installed")))]
use super::mipmap;

#[cfg(any(test, not(feature = "installed")))]
mod mip_strategy;

const IMAGE_FRAMES: u64 = 2;
#[cfg(any(test, not(feature = "installed")))]
const EXPERIMENTAL_MIP_LINGER_FRAMES: u64 = 512;

// Experimental, per-process fixed cache policy. The installed binary cannot
// activate it. Explicit opt-in keeps the old 2-frame policy intact otherwise.
#[cfg(any(test, not(feature = "installed")))]
fn mip_linger_enabled() -> bool {
    static LINGER: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *LINGER.get_or_init(|| {
        !cfg!(feature = "installed")
            && std::env::var("AKULA_EXPERIMENTAL_IMAGE_MIP").ok().as_deref() == Some("1")
            && std::env::var("AKULA_EXPERIMENTAL_IMAGE_MIP_LINGER").ok().as_deref() == Some("1")
    })
}

// Developer-only per-image prefilter decision provenance. Trace ephemeral
// image IDs, never filenames/paths/pixel bytes. Once per (ID, reason).
#[cfg(not(feature = "installed"))]
fn trace_mip_decision(
    id: u64, reason: &'static str, level: u8, source: &ImageSource,
    geometry: Affine, brush: Affine,
) {
    static ENABLED: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    if !*ENABLED.get_or_init(|| {
        std::env::var("AKULA_EXPERIMENTAL_IMAGE_RESOLVE_PROOF").ok().as_deref() == Some("1")
    }) {
        return;
    }
    static SEEN: std::sync::OnceLock<
        std::sync::Mutex<std::collections::HashSet<(u64, &'static str)>>
    > = std::sync::OnceLock::new();
    if SEEN.get_or_init(Default::default)
        .lock().unwrap_or_else(|e| e.into_inner())
        .insert((id, reason))
    {
        let g = geometry.as_coeffs();
        let b = brush.as_coeffs();
        eprintln!(
            "AKULA_IMAGE_MIP_DECISION image_id={id} reason={reason} level={level} pixmap={} geom={g:?} brush={b:?}",
            matches!(source, ImageSource::Pixmap(_))
        );
    }
}

// Developer-only selective L2 experiment. This is never an installed feature.
#[cfg(any(test, not(feature = "installed")))]
fn mip_direct_l2_enabled() -> bool {
    static DIRECT: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *DIRECT.get_or_init(|| {
        !cfg!(feature = "installed")
            && std::env::var("AKULA_EXPERIMENTAL_IMAGE_MIP").ok().as_deref() == Some("1")
            && std::env::var("AKULA_EXPERIMENTAL_IMAGE_MIP_DIRECT_L2").ok().as_deref() == Some("1")
    })
}

// Counters are local to an opt-in developer renderer, with no logging in the
// per-image hot path. Installed builds do not compile these fields.
#[cfg(not(feature = "installed"))]
#[derive(Default)]
struct MipDiagnostics {
    requests: u64,
    final_hits: u64,
    generated: u64,
    generated_pixels: u64,
    evicted: u64,
    build_nanos: u128,
    distinct_requested_ids: std::collections::HashSet<u64>,
    // Only hashed on the first request for each runtime ID; three
    // complete scanlines are sufficient to distinguish the deterministic
    // benchmark's seeded PNGs. This is NOT a full-content file hash.
    distinct_sampled_pixel_fingerprints: std::collections::HashSet<blake3::Hash>,
}

#[derive(Default)]
pub struct Images {
    sources: HashMap<u64, (ImageSource, u64, Option<Weak<()>>)>,
    /// Image ID + level, strictly bounded to 32 MiB. Only developer builds
    /// compile/use this cache; installed production has no mip-cache field.
    #[cfg(any(test, not(feature = "installed")))]
    mips: HashMap<(u64, u8), (Arc<Pixmap>, u64)>,
    frame: u64,
    #[cfg(not(feature = "installed"))]
    diag: MipDiagnostics,
}

impl Images {
    #[cfg(not(feature = "installed"))]
    pub(super) fn diagnostic_counters(&self) -> (u128, u64, u64) {
        (self.diag.build_nanos, self.diag.final_hits, self.diag.generated)
    }

    fn source(&mut self, data: &ImageData) -> ImageSource {
        let frame = self.frame;
        let (source, used, _) = self.sources.entry(data.data.id()).or_insert_with(|| {
            if data.width == 0 || data.height == 0 {
                return (ImageSource::Pixmap(Arc::new(vello_cpu::Pixmap::new(1, 1))), frame, None);
            }
            if let Some((pixmap, owner)) = crate::render::surface::find(data.data.id()) {
                return (ImageSource::Pixmap(pixmap), frame, Some(owner));
            }
            let source = match crate::render::pixels::lookup(data.data.id()) {
                Some(pixmap) => ImageSource::Pixmap(pixmap),
                None if data.data.data().len() != data.width as usize * data.height as usize * 4 => ImageSource::Pixmap(Arc::new(vello_cpu::Pixmap::new(1, 1))),
                None => ImageSource::from_peniko_image_data(data),
            };
            (source, frame, None)
        });
        *used = frame;
        source.clone()
    }

    /// Reuse a premultiplied mipmap for the same image ID and level.
    #[cfg(any(test, not(feature = "installed")))]
    fn mip_source(&mut self, id: u64, original: &ImageSource, level: u8) -> Option<ImageSource> {
        self.mip_source_budget(id, original, level, mipmap::MAX_EXTRA_BYTES)
    }

    /// Reserve every missing mip level BEFORE allocating anything. A request
    /// denied by the budget must not populate partial, unusable cache levels.
    #[cfg(any(test, not(feature = "installed")))]
    fn mip_source_budget(&mut self, id: u64, original: &ImageSource, level: u8, budget: usize) -> Option<ImageSource> {
        self.mip_source_with_policy(id, original, level, budget, mip_linger_enabled())
    }

    #[cfg(any(test, not(feature = "installed")))]
    fn mip_source_with_policy(
        &mut self, id: u64, original: &ImageSource, level: u8,
        budget: usize, reclaim_old: bool,
    ) -> Option<ImageSource> {
        self.mip_source_with_strategy(
            id, original, level, budget, reclaim_old, mip_direct_l2_enabled(),
        )
    }

    pub fn next_frame(&mut self) {
        #[cfg(all(feature = "installed", not(test)))]
        {
            self.frame += 1;
            let frame = self.frame;
            self.sources.retain(|_, (_, used, owner)| {
                frame - *used < IMAGE_FRAMES
                    && owner.as_ref().is_none_or(|o| o.strong_count() > 0)
            });
        }
        #[cfg(any(test, not(feature = "installed")))]
        {
            let mip_frames = if mip_linger_enabled() {
                EXPERIMENTAL_MIP_LINGER_FRAMES
            } else {
                IMAGE_FRAMES
            };
            self.next_frame_with_mip_lifetime(mip_frames);
        }
    }

    #[cfg(any(test, not(feature = "installed")))]
    fn next_frame_with_mip_lifetime(&mut self, mip_frames: u64) {
        self.frame += 1;
        let frame = self.frame;
        self.sources.retain(|_, (_, used, owner)| frame - *used < IMAGE_FRAMES && owner.as_ref().is_none_or(|o| o.strong_count() > 0));
        #[cfg(not(feature = "installed"))]
        let previous_count = self.mips.len();
        self.mips.retain(|_, (_, last)| frame - *last < mip_frames);
        #[cfg(not(feature = "installed"))]
        {
            self.diag.evicted += (previous_count - self.mips.len()) as u64;
            // This diagnostic prints once per 128 real frame passes, not per
            // image paint, so it cannot dominate the measured frame p95.
            // Keep normal diagnostics sparse; in the multisource stress
            // experiment report every 32 frames so the last sample does not
            // undercount sources visited during a six-second fling.
            let multisource = std::env::var("AKULA_EXPERIMENTAL_IMAGE_DISTINCT_PROOF")
                .ok().as_deref() == Some("1");
            if (frame % 128 == 0 || (multisource && frame % 32 == 0))
                && std::env::var("AKULA_EXPERIMENTAL_IMAGE_MIP_PROOF").ok().as_deref() == Some("1")
            {
                eprintln!(
                    "AKULA_MIP_CACHE frames={frame} requests={} final_hits={} generated={} generated_pixels={} evicted={} generated_ms={:.3} resident_levels={} distinct_requested_ids={} distinct_sampled_pixel_fingerprints={}",
                    self.diag.requests, self.diag.final_hits, self.diag.generated,
                    self.diag.generated_pixels, self.diag.evicted,
                    self.diag.build_nanos as f64 / 1_000_000.0, self.mips.len(),
                    self.diag.distinct_requested_ids.len(),
                    self.diag.distinct_sampled_pixel_fingerprints.len(),
                );
            }
        }
    }
}

pub fn brush_to_paint(brush: BrushRef<'_>, composite: Composite, images: &mut Images) -> PaintType {
    match brush.to_owned().multiply_alpha(composite.alpha) {
        Brush::Solid(c) => Brush::Solid(c),
        Brush::Gradient(g) => Brush::Gradient(g),
        Brush::Image(image) => Brush::Image(Image { image: images.source(&image.image), sampler: image.sampler }),
    }
}


/// Installed Akula never even examines the experimental image flags.
/// This is the original paint path, with no mipmap cache allocation or
/// developer-only environment lookups in a signed/installed build.
#[cfg(feature = "installed")]
pub fn brush_to_paint_trial(
    brush: BrushRef<'_>,
    composite: Composite,
    images: &mut Images,
    _effective_geometry: Affine,
    brush_transform: Affine,
) -> (PaintType, Affine) {
    (brush_to_paint(brush, composite, images), brush_transform)
}

/// Experimental Akula-owned image minification. Never intercepts glifo's
/// glyph atlas or touches non-image brushes. The opt-in flags are sampled
/// once per process, BEFORE the first paint; benchmark processes get separate
/// environments and regular draw calls avoid repeated getenv/allocations.
#[cfg(not(feature = "installed"))]
pub fn brush_to_paint_trial(
    brush: BrushRef<'_>,
    composite: Composite,
    images: &mut Images,
    effective_geometry: Affine,
    brush_transform: Affine,
) -> (PaintType, Affine) {
    static ENABLED: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    let enabled = *ENABLED.get_or_init(|| {
        std::env::var("AKULA_EXPERIMENTAL_IMAGE_MIP").ok().as_deref() == Some("1")
    });
    if !enabled {
        let mut paint = brush_to_paint(brush, composite, images);
        apply_factorial_filter_from_env(&mut paint);
        return (paint, brush_transform);
    }
    static BILINEAR: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    let use_bilinear = *BILINEAR.get_or_init(|| {
        std::env::var("AKULA_EXPERIMENTAL_IMAGE_MIP_FILTER").ok().as_deref() == Some("medium")
    });
    brush_to_paint_candidate_tuned(
        brush, composite, images, effective_geometry, brush_transform, true, use_bilinear,
    )
}

// Four-cell sampler × mipmap experiment: the original image brush may
// already have Medium quality, so a no-op "High→Medium" downgrade is not
// adequate evidence. Force the exact sampler quality in *all four* developer
// processes, then demand a positive native image brush witness.
#[cfg(any(test, not(feature = "installed")))]
fn force_image_sample_quality(paint: &mut PaintType, selection: u8) -> bool {
    let Brush::Image(image) = paint else { return false };
    match selection {
        1 => image.sampler.quality = ImageQuality::High,
        2 => image.sampler.quality = ImageQuality::Medium,
        _ => return false,
    }
    true
}

#[cfg(not(feature = "installed"))]
fn apply_factorial_filter_from_env(paint: &mut PaintType) {
    static FORCE: std::sync::OnceLock<u8> = std::sync::OnceLock::new();
    let selected = *FORCE.get_or_init(|| {
        match std::env::var("AKULA_EXPERIMENTAL_IMAGE_FILTER_FORCE").ok().as_deref() {
            Some("high") => 1,
            Some("medium") => 2,
            _ => 0,
        }
    });
    if !force_image_sample_quality(paint, selected) {
        return;
    }
    if std::env::var("AKULA_EXPERIMENTAL_IMAGE_FILTER_PROOF").ok().as_deref() == Some("1") {
        static HIGH: std::sync::Once = std::sync::Once::new();
        static MEDIUM: std::sync::Once = std::sync::Once::new();
        match selected {
            1 => HIGH.call_once(|| eprintln!("AKULA_FILTER_FORCED_HIGH_APPLIED")),
            2 => MEDIUM.call_once(|| eprintln!("AKULA_FILTER_FORCED_MEDIUM_APPLIED")),
            _ => {}
        }
    }
}

// Test-only direct activation, independent of environment and OnceLock.
#[cfg(test)]
fn brush_to_paint_candidate(
    brush: BrushRef<'_>,
    composite: Composite,
    images: &mut Images,
    effective_geometry: Affine,
    brush_transform: Affine,
    enabled: bool,
) -> (PaintType, Affine) {
    brush_to_paint_candidate_tuned(
        brush, composite, images, effective_geometry, brush_transform, enabled, false,
    )
}

// Compare the existing bicubic mip candidate to a developer-only bilinear
// candidate without changing users' original ImageBrush quality.
#[cfg(any(test, not(feature = "installed")))]
fn brush_to_paint_candidate_tuned(
    brush: BrushRef<'_>,
    composite: Composite,
    images: &mut Images,
    effective_geometry: Affine,
    brush_transform: Affine,
    enabled: bool,
    use_bilinear: bool,
) -> (PaintType, Affine) {
    let original_id = if let BrushRef::Image(image) = &brush {
        Some(image.image.data.id())
    } else {
        None
    };
    let mut paint = brush_to_paint(brush, composite, images);
    #[cfg(not(feature = "installed"))]
    apply_factorial_filter_from_env(&mut paint);
    if !enabled {
        return (paint, brush_transform);
    }
    let Some(id) = original_id else { return (paint, brush_transform) };
    let Brush::Image(image) = &mut paint else { return (paint, brush_transform) };
    if !matches!(image.sampler.quality, ImageQuality::Medium | ImageQuality::High) {
        #[cfg(not(feature = "installed"))]
        trace_mip_decision(id, "quality", 0, &image.image, effective_geometry, brush_transform);
        return (paint, brush_transform);
    }
    if image.sampler.x_extend != Extend::Pad || image.sampler.y_extend != Extend::Pad {
        #[cfg(not(feature = "installed"))]
        trace_mip_decision(id, "extend", 0, &image.image, effective_geometry, brush_transform);
        return (paint, brush_transform);
    }
    let level = mipmap::level_for_transform(effective_geometry * brush_transform);
    if level == 0 {
        #[cfg(not(feature = "installed"))]
        trace_mip_decision(id, "transform", 0, &image.image, effective_geometry, brush_transform);
        return (paint, brush_transform);
    }
    if let Some(reduced) = images.mip_source(id, &image.image, level) {
        #[cfg(not(feature = "installed"))]
        trace_mip_decision(id, "used", level, &image.image, effective_geometry, brush_transform);
        // A real GUI A/B is invalid without evidence that an image took this path.
        // Emit once only in explicit developer diagnostic mode.
        if !cfg!(feature = "installed")
            && std::env::var("AKULA_EXPERIMENTAL_IMAGE_MIP_PROOF").ok().as_deref() == Some("1")
        {
            static FIRST_APPLIED: std::sync::Once = std::sync::Once::new();
            FIRST_APPLIED.call_once(|| eprintln!("AKULA_MIP_APPLIED level={level}"));
        }
        image.image = reduced;
        if use_bilinear && image.sampler.quality == ImageQuality::High {
            // mipmap::half has already integrated the larger source area.
            // Compare Vello's optimized bilinear path with the current
            // bicubic path; never change Medium/Low or non-mip brushes.
            image.sampler.quality = ImageQuality::Medium;
        }
        // Compensate the reduced image inside the existing brush transform.
        // Geometry, clipping, draw alpha and alignment stay unchanged.
        return (paint, brush_transform * Affine::scale(f64::from(1_u16 << level)));
    }
    #[cfg(not(feature = "installed"))]
    trace_mip_decision(id, "unavailable", level, &image.image, effective_geometry, brush_transform);
    (paint, brush_transform)
}

pub fn geometry_to_path(geom: GeometryRef<'_>, tolerance: f64) -> BezPath {
    match geom {
        GeometryRef::Rect(r) => r.to_path(tolerance),
        GeometryRef::RoundedRect(rr) => rr.to_path(tolerance),
        GeometryRef::Path(p) => p.clone(),
        GeometryRef::OwnedPath(p) => p,
    }
}

pub fn clip_to_path(clip: ClipRef<'_>, tolerance: f64) -> (Affine, BezPath, Fill) {
    match clip {
        ClipRef::Fill { transform, shape, fill_rule } => {
            (transform, geometry_to_path(shape, tolerance), fill_rule)
        }
        ClipRef::Stroke { transform, shape, stroke: style } => {
            let path = geometry_to_path(shape, tolerance);
            let outline = stroke(path.iter(), style, &StrokeOpts::default(), tolerance);
            (transform, outline, Fill::NonZero)
        }
    }
}

pub fn filters_to_vello(filters: &[Filter]) -> Option<VelloFilter> {
    let mut graph = FilterGraph::new();
    let mut last = None;
    for f in filters {
        let primitive = match *f {
            Filter::Flood { color } => FilterPrimitive::Flood { color },
            Filter::Blur { std_deviation_x, std_deviation_y } => FilterPrimitive::GaussianBlur {
                std_deviation: std_deviation_x.max(std_deviation_y),
                edge_mode: EdgeMode::None,
            },
            Filter::DropShadow { dx, dy, std_deviation_x, std_deviation_y, color } => {
                FilterPrimitive::DropShadow {
                    dx,
                    dy,
                    std_deviation: std_deviation_x.max(std_deviation_y),
                    color,
                    edge_mode: EdgeMode::None,
                }
            }
            Filter::Offset { dx, dy } => FilterPrimitive::Offset { dx, dy },
        };
        last = Some(graph.add(primitive, None));
    }
    let out = last?;
    graph.set_output(out);
    Some(VelloFilter { graph: Arc::new(graph) })
}

pub fn invisible(brush: &BrushRef<'_>, composite: Composite) -> bool {
    composite.alpha <= 0.0 || composite.blend == masonry::peniko::BlendMode::default() && matches!(brush, BrushRef::Solid(color) if color.components[3] <= 0.0)
}

pub fn shape_bounds(shape: &GeometryRef<'_>) -> Rect {
    match shape {
        GeometryRef::Rect(r) => *r,
        GeometryRef::RoundedRect(rr) => rr.rect(),
        GeometryRef::Path(p) => p.bounding_box(),
        GeometryRef::OwnedPath(p) => p.bounding_box(),
    }
}

pub fn line_bounds(y: f32, font_size: f32, glyph_transform: Option<Affine>, transform: Affine) -> Rect {
    let size = f64::from(font_size);
    let local = Rect::new(-1e7, f64::from(y) - size * 1.25, 1e7, f64::from(y) + size * 0.5);
    let local = glyph_transform.map_or(local, |g| g.transform_rect_bbox(local).union(local));
    transform.transform_rect_bbox(local)
}

#[cfg(test)]
mod mipmap_integration_tests;

// This exercises the actual Akula image-brush converter and Vello CPU rasterizer
// on an in-repository PNG. The reference is a direct full-footprint area sum,
// independent of mipmap::half and of Vello's sampling implementation.
#[cfg(test)]
mod image_scene_tests;

#[cfg(test)]
mod mipmap_stage_benchmarks;

// Independent fractional-footprint reference for odd real-photo dimensions.
// Unlike mipmap::half, expected output integrates the actual ORIGINAL RGBA.
#[cfg(test)]
mod fractional_odd_quality_tests;

// Adversarial alpha/clip scene following the same brush transform and rounded
// crop semantics as ui::editor::embed::media::paint::draw_image.
// Transparent saturated RGB must never bleed onto a white background.
#[cfg(test)]
mod mipmap_crop_alpha_edge_tests;

// Independent coverage check for the exact 8px rounded image-frame radius used
// by the editor. The expected mask is a supersampled *analytic shape*, not a
// Vello output or a second invocation of the same clip renderer.
#[cfg(test)]
mod mipmap_rounded_coverage_tests;

#[cfg(test)]
#[path = "convert_adaptive_lod_tests.rs"]
mod adaptive_lod_tests;
#[cfg(test)]
mod zero_size_tests;
