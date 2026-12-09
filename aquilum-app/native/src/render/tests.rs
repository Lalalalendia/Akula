use std::sync::Arc;

use masonry::app::{RenderRoot, RenderRootOptions, WindowSizePolicy};
use masonry::core::{NewWidget, WidgetTag};
use masonry::dpi::PhysicalSize;
use masonry::peniko::Color;
use masonry::theme::default_property_set;
use masonry::widgets::TextArea;

use super::*;

const W: u16 = 400;
const H: u16 = 120;
const BG: Color = Color::from_rgb8(0x1f, 0x1f, 0x22);
const TAG: WidgetTag<TextArea<true>> = WidgetTag::named("t");

fn root(text: &str, scale: f64) -> RenderRoot {
    let options = RenderRootOptions {
        default_properties: Arc::new(default_property_set()),
        use_system_fonts: true,
        size_policy: WindowSizePolicy::User,
        size: PhysicalSize::new(u32::from(W), u32::from(H)),
        scale_factor: scale,
        test_font: None,
    };
    let area = TextArea::new_editable(text);
    RenderRoot::new(NewWidget::new(area).with_tag(TAG).erased(), |_| (), options)
}

struct Px {
    r: u8,
    g: u8,
    b: u8,
}

fn color_bbox(renderer: &Renderer) -> Option<(u32, u32, u32, u32)> {
    let mut bbox: Option<(u32, u32, u32, u32)> = None;
    for y in 0..u32::from(H) {
        for x in 0..u32::from(W) {
            let p = renderer.frame.2[usize::try_from(y * u32::from(W) + x).unwrap()];
            let px = Px { r: (p >> 16) as u8, g: (p >> 8) as u8, b: p as u8 };
            let bg_dist = (i32::from(px.r) - 0x1f).abs() + (i32::from(px.g) - 0x1f).abs() + (i32::from(px.b) - 0x22).abs();
            if bg_dist < 40 {
                continue;
            }
            let is_gray = (i32::from(px.r) - i32::from(px.g)).abs() < 15 && (i32::from(px.g) - i32::from(px.b)).abs() < 15;
            if is_gray {
                continue;
            }
            bbox = Some(match bbox {
                None => (x, y, x, y),
                Some((x0, y0, x1, y1)) => (x0.min(x), y0.min(y), x1.max(x), y1.max(y)),
            });
        }
    }
    bbox
}

fn render_emoji(scale: f64) -> (u32, u32, u32, u32) {
    let (layers, _) = root("ab 🦀", scale).redraw();
    let mut renderer = Renderer::new(0);
    renderer.render(&layers, W, H, scale, BG).expect("кадр");
    color_bbox(&renderer).expect("эмодзи нарисован")
}

/// На imaging_vello_cpu 0.0.1 (vello_cpu 0.0.7) масштаб окна не применялся к цветным глифам.
#[test]
fn color_glyphs_follow_window_scale() {
    let (x0, y0, x1, _) = render_emoji(1.0);
    let (sx0, sy0, sx1, _) = render_emoji(1.75);
    let near = |a: u32, b: f64| (f64::from(a) - b).abs() <= 3.0;
    assert!(near(sx0, f64::from(x0) * 1.75), "x: {x0} → {sx0}");
    assert!(near(sy0, f64::from(y0) * 1.75), "y: {y0} → {sy0}");
    assert!(near(sx1 - sx0, f64::from(x1 - x0) * 1.75), "ширина: {} → {}", x1 - x0, sx1 - sx0);
}

#[test]
#[ignore]
fn big_image_frame_cost() {
    let (w, h) = (3000u32, 2000u32);
    let data = masonry::peniko::ImageData {
        data: masonry::peniko::Blob::new(Arc::new(vec![200u8; (w * h * 4) as usize])),
        format: masonry::peniko::ImageFormat::Rgba8,
        alpha_type: masonry::peniko::ImageAlphaType::Alpha,
        width: w,
        height: h,
    };
    let image = masonry::widgets::Image::new(masonry::peniko::ImageBrush::new(data));
    let options = RenderRootOptions {
        default_properties: Arc::new(default_property_set()),
        use_system_fonts: true,
        size_policy: WindowSizePolicy::User,
        size: PhysicalSize::new(1200, 800),
        scale_factor: 1.0,
        test_font: None,
    };
    let mut root = RenderRoot::new(NewWidget::new(image).erased(), |_| (), options);
    let mut renderer = Renderer::new(2);
    let frames = 20;
    let start = std::time::Instant::now();
    for _ in 0..frames {
        let (layers, _) = root.redraw();
        renderer.draw_frame(&layers, 1200, 800, 1.0, BG, true).unwrap();
    }
    eprintln!("кадр с картинкой 3000×2000: {:?}", start.elapsed() / frames);
}

#[test]
fn published_frame_survives_regions_that_miss_it() {
    use masonry::kurbo::Affine;
    let mut surfaces = surface::Surfaces::default();
    let frame = surfaces.frame(8, 8, [200, 30, 30], |_| {});
    let mut painter = paint::Painter::new(8, 8, paint::settings(0));
    let mut center = |with_image: bool| {
        painter.begin(0, 0, 8, 8);
        if with_image {
            masonry::imaging::Painter::new(&mut painter).draw_image(&frame, Affine::IDENTITY);
        }
        painter.finish().unwrap();
        let mut pixmap = vello_cpu::Pixmap::new(8, 8);
        painter.ctx.render_with(&mut pixmap, &mut painter.resources, vello_cpu::RasterizerSettings::default());
        pixmap.data()[4 * 8 + 4].r
    };
    assert_eq!(center(true), 200, "кадр не нарисован");
    for _ in 0..3 {
        center(false);
    }
    assert_eq!(center(true), 200, "кадр пропал после областей, которые его не задевали");
}

#[test]
fn overlay_leaves_no_trace() {
    use super::overlay::{Mark, Overlay};
    use super::stamp::Stamps;
    use crate::output::Area;
    let (w, h) = (64u16, 48u16);
    let clean: Vec<u32> = (0..u32::from(w) * u32::from(h)).map(|i| 0xff00_0000 | i.wrapping_mul(2_654_435_761) >> 8).collect();
    let mut canvas = (w, h, clean.clone());
    let mut overlay = Overlay::default();
    let mut stamps = Stamps::default();
    overlay.on = true;
    overlay.flash(Area { x: 4, y: 6, w: 20, h: 10 }, Mark::Raster);
    let shown = overlay.show(&mut canvas, &mut stamps, &[(Area { x: 0, y: 0, w: 64, h: 48 }, Mark::Region), (Area { x: 60, y: 40, w: 30, h: 30 }, Mark::Layer)]);
    assert!(shown.is_some());
    assert_ne!(canvas.2, clean, "подсветка видна");
    stamps.restore(&mut canvas);
    assert_eq!(canvas.2, clean, "после подсветки холст прежний");
}

#[cfg(any(target_arch = "x86", target_arch = "x86_64"))]
fn available_simd_pair() -> Option<(vello_cpu::Level, vello_cpu::Level)> {
    // Level::try_detect is the same CPU capability source as production's
    // RenderSettings::default. Never use unchecked AVX2 feature assumptions.
    let detected = vello_cpu::RenderSettings::default().level;
    let sse = detected.as_sse4_2()?;
    let avx = detected.as_avx2()?;
    Some((vello_cpu::Level::Sse4_2(sse), vello_cpu::Level::Avx2(avx)))
}

#[cfg(any(target_arch = "x86", target_arch = "x86_64"))]
fn colored_image_root(width: u16, height: u16) -> RenderRoot {
    use masonry::peniko::{ImageAlphaType, ImageBrush, ImageData, ImageFormat};
    use masonry::widgets::Image;

    let pixels = (0..(512_u32 * 512))
        .flat_map(|index| {
            let x = (index % 512) as u8;
            let y = (index / 512) as u8;
            [x.wrapping_mul(13), y.wrapping_mul(7), x ^ y, 128 + (x % 127)]
        })
        .collect::<Vec<_>>();
    let data = ImageData {
        data: masonry::peniko::Blob::new(Arc::new(pixels)),
        format: ImageFormat::Rgba8,
        alpha_type: ImageAlphaType::Alpha,
        width: 512,
        height: 512,
    };
    let options = RenderRootOptions {
        default_properties: Arc::new(default_property_set()),
        use_system_fonts: true,
        size_policy: WindowSizePolicy::User,
        size: PhysicalSize::new(u32::from(width), u32::from(height)),
        scale_factor: 1.0,
        test_font: None,
    };
    RenderRoot::new(
        NewWidget::new(Image::new(ImageBrush::new(data))).erased(),
        |_| (),
        options,
    )
}

#[cfg(any(target_arch = "x86", target_arch = "x86_64"))]
fn compare_simd_frames(
    case: &str,
    layers: &masonry::app::VisualLayerPlan,
    width: u16,
    height: u16,
    sse: vello_cpu::Level,
    avx: vello_cpu::Level,
    threads: u16,
) {
    let mut baseline = Renderer::with_simd_level_for_test(threads, sse);
    let mut candidate = Renderer::with_simd_level_for_test(threads, avx);
    baseline.draw_frame(layers, width, height, 1.0, BG, true).unwrap();
    candidate.draw_frame(layers, width, height, 1.0, BG, true).unwrap();
    let old = baseline.frame_pixels();
    let new = candidate.frame_pixels();
    assert_eq!(old.len(), new.len());
    let different = old.iter().zip(new).filter(|(a, b)| a != b).count();
    assert_eq!(
        different,
        0,
        "{case}, threads={threads}: SSE4.2 and AVX2 produced {different} unequal RGBA pixels out of {}",
        old.len()
    );
}

#[cfg(any(target_arch = "x86", target_arch = "x86_64"))]
#[test]
fn avx2_raster_matches_sse4_2_pixels() {
    let Some((sse, avx)) = available_simd_pair() else {
        eprintln!("SKIP-SIMD-PARITY no hardware AVX2+x86-v3 support");
        return;
    };
    let (text, _) = root("Unicode 😀 и кириллица. Bold-ish visual text with numbers 0123456789.", 1.0).redraw();
    let (image, _) = colored_image_root(800, 600).redraw();
    for threads in [0, 2] {
        compare_simd_frames("text", &text, W, H, sse, avx, threads);
        compare_simd_frames("rgba_image", &image, 800, 600, sse, avx, threads);
    }
    eprintln!("PASS-SIMD-PARITY text+image, single+multithread, identical pixels");
}

#[cfg(any(target_arch = "x86", target_arch = "x86_64"))]
fn bench_simd_frames(
    case: &str,
    layers: &masonry::app::VisualLayerPlan,
    width: u16,
    height: u16,
    sse: vello_cpu::Level,
    avx: vello_cpu::Level,
    threads: u16,
) {
    use std::hint::black_box;
    use std::time::Instant;

    let mut baseline = Renderer::with_simd_level_for_test(threads, sse);
    let mut candidate = Renderer::with_simd_level_for_test(threads, avx);
    baseline.draw_frame(layers, width, height, 1.0, BG, true).unwrap();
    candidate.draw_frame(layers, width, height, 1.0, BG, true).unwrap();
    assert_eq!(
        baseline.frame_pixels(),
        candidate.frame_pixels(),
        "SIMD benchmark refuses to time divergent {case} frames"
    );

    fn sample(
        renderer: &mut Renderer,
        layers: &masonry::app::VisualLayerPlan,
        width: u16,
        height: u16,
    ) -> f64 {
        let start = Instant::now();
        for _ in 0..12 {
            renderer.draw_frame(layers, width, height, 1.0, BG, true).unwrap();
            black_box(renderer.frame_pixels());
        }
        start.elapsed().as_secs_f64() * 1000.0 / 12.0
    }

    let mut old = Vec::new();
    let mut new = Vec::new();
    // 6 ABBA rounds on the same CPU, in one binary, with warmed renderers.
    for _ in 0..6 {
        old.push(sample(&mut baseline, layers, width, height));
        new.push(sample(&mut candidate, layers, width, height));
        new.push(sample(&mut candidate, layers, width, height));
        old.push(sample(&mut baseline, layers, width, height));
    }
    old.sort_by(f64::total_cmp);
    new.sort_by(f64::total_cmp);
    let baseline_ms = (old[5] + old[6]) / 2.0;
    let avx2_ms = (new[5] + new[6]) / 2.0;
    eprintln!(
        "BENCH-AVX2 case={case} threads={threads} sse_ms={baseline_ms:.4} avx2_ms={avx2_ms:.4} ratio={:.3}",
        baseline_ms / avx2_ms
    );
}

#[cfg(any(target_arch = "x86", target_arch = "x86_64"))]
#[test]
#[ignore = "explicit release-mode SIMD parity and ABBA experiment"]
fn benchmark_avx2_vs_sse4() {
    let Some((sse, avx)) = available_simd_pair() else {
        eprintln!("SKIP-AVX2 no hardware x86-v3 SIMD capability; not a benchmark result");
        return;
    };
    let (text, _) = root("Unicode 😀 и кириллица. Bold-ish visual text with numbers 0123456789.", 1.0).redraw();
    let (image, _) = colored_image_root(800, 600).redraw();
    for threads in [0, 2] {
        bench_simd_frames("text", &text, W, H, sse, avx, threads);
        bench_simd_frames("rgba_image", &image, 800, 600, sse, avx, threads);
    }
}


#[test]
fn unchanged_frame_skips_raster_and_full_repaint_keeps_pixels() {
    let (layers, _) = root("Unicode and unchanged frame", 1.0).redraw();
    let mut renderer = Renderer::new_fixed_for_test(0);
    renderer.draw_frame(&layers, W, H, 1.0, BG, true).unwrap();
    let first = renderer.frame_pixels().to_vec();
    assert_eq!(renderer.last_stages.raster_pixels, u64::from(W) * u64::from(H));

    renderer.draw_frame(&layers, W, H, 1.0, BG, false).unwrap();
    assert_eq!(renderer.last_stages.raster_pixels, 0);
    assert_eq!(renderer.last_stages.shifted_pixels, 0);
    assert_eq!(renderer.frame_pixels(), first.as_slice());

    renderer.draw_frame(&layers, W, H, 1.0, BG, true).unwrap();
    assert_eq!(renderer.last_stages.raster_pixels, u64::from(W) * u64::from(H));
    assert_eq!(renderer.frame_pixels(), first.as_slice());
}
