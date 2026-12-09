    use super::*;
    use masonry::peniko::{ImageAlphaType, ImageBrush};
    use vello_cpu::PixelMetadata;

    fn test_brush(width: u16, height: u16) -> ImageBrush {
        let raw = vec![120, 60, 30, 255].repeat(usize::from(width) * usize::from(height));
        crate::render::pixels::brush(Pixmap::from_parts(
            raw, width, height,
            PixelMetadata::new(ImageAlphaType::AlphaPremultiplied, false),
        )).with_quality(ImageQuality::High)
    }

    #[cfg(feature = "installed")]
    #[test]
    fn installed_build_uses_original_paint_path_without_mipmaps() {
        let brush = test_brush(128, 128);
        let mut images = Images::default();
        let (paint, brush_transform) = brush_to_paint_trial(
            BrushRef::Image(brush.as_ref()), Composite::default(), &mut images,
            Affine::scale(1.0 / 16.0), Affine::IDENTITY,
        );
        let Brush::Image(image) = paint else { panic!("expected image brush") };
        let ImageSource::Pixmap(original) = image.image else { panic!("expected pixmap") };
        assert_eq!((original.width(), original.height()), (128, 128));
        assert_eq!(brush_transform, Affine::IDENTITY);
        assert!(images.mips.is_empty(), "installed build must not generate mips");
    }

    #[test]
    fn factorial_force_proves_both_samplers_from_a_medium_default() {
        let original = test_brush(128, 129).with_quality(ImageQuality::Medium);
        let mut images = Images::default();
        let mut paint = brush_to_paint(BrushRef::Image(original.as_ref()), Composite::default(), &mut images);
        assert!(force_image_sample_quality(&mut paint, 1));
        let Brush::Image(high) = &paint else { panic!("expected image") };
        assert_eq!(high.sampler.quality, ImageQuality::High);
        let ImageSource::Pixmap(ref high_px) = high.image else { panic!("pixmap expected") };
        assert_eq!((high_px.width(), high_px.height()), (128, 129));
        let high_bytes = high_px.data_as_u8_slice().to_vec();
        assert!(force_image_sample_quality(&mut paint, 2));
        let Brush::Image(medium) = &paint else { panic!("expected image") };
        assert_eq!(medium.sampler.quality, ImageQuality::Medium);
        let ImageSource::Pixmap(ref medium_px) = medium.image else { panic!("pixmap expected") };
        assert_eq!(medium_px.data_as_u8_slice(), high_bytes.as_slice());
        assert!(images.mips.is_empty(), "quality override cannot build mip levels");
        assert!(!force_image_sample_quality(&mut paint, 0));
    }

    #[test]
    fn paint_selection_is_opt_in_and_keeps_image_geometry() {
        let brush = test_brush(128, 128);
        let mut images = Images::default();
        let geometry = Affine::scale(1.0 / 8.0);
        let (baseline, untouched) = brush_to_paint_candidate(
            BrushRef::Image(brush.as_ref()), Composite::default(), &mut images,
            geometry, Affine::IDENTITY, false,
        );
        assert_eq!(untouched, Affine::IDENTITY);
        let Brush::Image(original) = baseline else { panic!("expected original image") };
        let ImageSource::Pixmap(original) = original.image else { panic!("expected pixmap") };
        assert_eq!((original.width(), original.height()), (128, 128));
        assert!(images.mips.is_empty());

        let (enabled, image_transform) = brush_to_paint_candidate(
            BrushRef::Image(brush.as_ref()), Composite::default(), &mut images,
            geometry, Affine::IDENTITY, true,
        );
        assert_eq!(image_transform, Affine::scale(4.0));
        let Brush::Image(candidate) = enabled else { panic!("expected candidate image") };
        let ImageSource::Pixmap(candidate) = candidate.image else { panic!("expected pixmap") };
        assert_eq!((candidate.width(), candidate.height()), (32, 32));
        assert!(!candidate.may_have_transparency());
        assert_eq!(images.mips.len(), 2);

        let (again, _) = brush_to_paint_candidate(
            BrushRef::Image(brush.as_ref()), Composite::default(), &mut images,
            geometry, Affine::IDENTITY, true,
        );
        let Brush::Image(again) = again else { panic!("expected cached image") };
        let ImageSource::Pixmap(again) = again.image else { panic!("expected pixmap") };
        assert!(Arc::ptr_eq(&candidate, &again), "same id/level reuses the mip");
        images.next_frame();
        assert_eq!(images.mips.len(), 2);
        images.next_frame();
        assert!(images.mips.is_empty(), "mips expire after two unused frames");
    }

    #[test]
    fn odd_dimensions_are_prefiltered_with_original_draw_geometry() {
        let brush = test_brush(127, 129);
        let mut images = Images::default();
        let (paint, transform) = brush_to_paint_candidate(
            BrushRef::Image(brush.as_ref()), Composite::default(), &mut images,
            Affine::scale(1.0 / 8.0), Affine::IDENTITY, true,
        );
        assert_eq!(transform, Affine::scale(4.0));
        let Brush::Image(image) = paint else { panic!("expected image") };
        let ImageSource::Pixmap(image) = image.image else { panic!("expected pixmap") };
        assert_eq!((image.width(), image.height()), (32, 33));
        assert_eq!(images.mips.len(), 2);
    }

    #[test]
    fn warm_final_mip_shortcut_does_not_keep_unused_levels_alive() {
        let brush = test_brush(128, 128);
        let mut images = Images::default();
        let src = images.source(&brush.image);
        let id = brush.image.data.id();

        let first = images.mip_source(id, &src, 2).expect("initial build");
        assert_eq!(images.mips.len(), 2);
        images.next_frame();
        let reused = images.mip_source(id, &src, 2).expect("warm final level");
        let (ImageSource::Pixmap(first), ImageSource::Pixmap(reused)) = (first, reused)
        else { panic!("unexpected source kind") };
        assert!(Arc::ptr_eq(&first, &reused));
        #[cfg(not(feature = "installed"))]
        {
            assert_eq!(images.diag.requests, 2);
            assert_eq!(images.diag.final_hits, 1);
            assert_eq!(images.diag.generated, 2);
        }
        images.next_frame();
        assert!(!images.mips.contains_key(&(id, 1)), "unused intermediate may expire");
        assert!(images.mips.contains_key(&(id, 2)), "requested final stays resident");

        let lower = images.mip_source(id, &src, 1).expect("lower level rebuilt");
        let ImageSource::Pixmap(lower) = lower else { panic!("unexpected source") };
        assert_eq!((lower.width(), lower.height()), (64, 64));
    }

    #[test]
    fn multiple_damage_regions_share_one_image_cache_epoch() {
        let mut painter = super::super::Painter::new(128, 128, super::super::settings(0));
        let brush = test_brush(128, 128);

        painter.begin(0, 0, 128, 128);
        let (first, _) = brush_to_paint_candidate(
            BrushRef::Image(brush.as_ref()), Composite::default(), &mut painter.images,
            Affine::scale(1.0 / 8.0), Affine::IDENTITY, true,
        );
        let Brush::Image(first) = first else { panic!("expected mip image") };
        let ImageSource::Pixmap(first) = first.image else { panic!("expected pixmap") };
        assert_eq!(painter.images.mips.len(), 2);
        let epoch = painter.images.frame;

        // Same visual frame, second dirty rectangle. Both Vello context and
        // clip reset, but the very same mip source must remain reusable.
        painter.begin_region(16, 0, 64, 128);
        assert_eq!(painter.images.frame, epoch);
        let (second, _) = brush_to_paint_candidate(
            BrushRef::Image(brush.as_ref()), Composite::default(), &mut painter.images,
            Affine::scale(1.0 / 8.0), Affine::IDENTITY, true,
        );
        let Brush::Image(second) = second else { panic!("expected mip image") };
        let ImageSource::Pixmap(second) = second.image else { panic!("expected pixmap") };
        assert!(Arc::ptr_eq(&first, &second), "do not rebuild mip per dirty region");

        // New frame advances the epoch, but the latest mip may still be used.
        painter.begin(0, 0, 128, 128);
        assert_eq!(painter.images.frame, epoch + 1);
        assert_eq!(painter.images.mips.len(), 2);
    }

    #[test]
    fn denied_mip_request_does_not_allocate_intermediate_levels() {
        let brush = test_brush(128, 128);
        let mut images = Images::default();
        let source = images.source(&brush.image);
        let id = brush.image.data.id();
        let needed = 64 * 64 * 4 + 32 * 32 * 4;
        assert!(images.mip_source_budget(id, &source, 2, needed - 1).is_none());
        assert!(images.mips.is_empty(), "no partial allocation on failed reservation");
        assert!(images.mip_source_budget(id, &source, 2, needed).is_some());
        assert_eq!(images.mips.len(), 2);
    }

    #[test]
    fn long_lived_mip_reuse_survives_scroll_gap_but_expires_within_cap() {
        let brush = test_brush(128, 128);
        let mut images = Images::default();
        let source = images.source(&brush.image);
        let id = brush.image.data.id();
        let first = images.mip_source_with_policy(
            id, &source, 2, mipmap::MAX_EXTRA_BYTES, true,
        ).expect("initial mipmap");
        let ImageSource::Pixmap(first) = first else { panic!("need pixmap") };
        for _ in 0..384 {
            images.next_frame_with_mip_lifetime(EXPERIMENTAL_MIP_LINGER_FRAMES);
        }
        let second = images.mip_source_with_policy(
            id, &source, 2, mipmap::MAX_EXTRA_BYTES, true,
        ).expect("reuse mipmap after scroll gap");
        let ImageSource::Pixmap(second) = second else { panic!("need pixmap") };
        assert!(Arc::ptr_eq(&first, &second), "must not recompute on image revisit");
        #[cfg(not(feature = "installed"))]
        {
            assert_eq!(images.diag.generated, 2, "no build after 384-frame absence");
        }
        for _ in 0..EXPERIMENTAL_MIP_LINGER_FRAMES {
            images.next_frame_with_mip_lifetime(EXPERIMENTAL_MIP_LINGER_FRAMES);
        }
        assert!(images.mips.is_empty(), "unused mips age out after 512 frames");
    }

    #[test]
    fn long_lived_cache_eviction_frees_lru_atomically_under_fixed_budget() {
        let first = test_brush(128, 128);
        let second = test_brush(128, 128);
        let mut images = Images::default();
        let a = images.source(&first.image);
        let b = images.source(&second.image);
        let aid = first.image.data.id();
        let bid = second.image.data.id();
        assert_ne!(aid, bid);
        let budget = 64 * 64 * 4 + 32 * 32 * 4;
        assert!(images.mip_source_with_policy(aid, &a, 2, budget, true).is_some());
        assert_eq!(images.mips.len(), 2);

        // A request that can NEVER fit must leave the previous cache intact.
        assert!(images.mip_source_with_policy(bid, &b, 2, budget - 1, true).is_none());
        assert!(images.mips.contains_key(&(aid, 2)));
        assert!(!images.mips.contains_key(&(bid, 1)));

        // At full size, evict A to give B its fair bounded share.
        assert!(images.mip_source_with_policy(bid, &b, 2, budget, true).is_some());
        assert_eq!(images.mips.len(), 2);
        assert!(!images.mips.contains_key(&(aid, 1)));
        assert!(!images.mips.contains_key(&(aid, 2)));
        assert!(images.mips.contains_key(&(bid, 2)));
        let bytes: usize = images.mips.values()
            .map(|(p, _)| usize::from(p.width()) * usize::from(p.height()) * 4)
            .sum();
        assert!(bytes <= budget);
    }

    #[test]
    fn long_lived_multi_image_churn_obeys_budget_and_reuses_recent_entries() {
        // Exercise the exact 32-MiB policy under a tiny budget, avoiding
        // enormous synthetic images on a shared CI runner.
        const MIP_BYTES: usize = (64 * 64 + 32 * 32) * 4;
        const BUDGET: usize = MIP_BYTES * 5;
        let brushes: Vec<_> = (0..16).map(|_| test_brush(128, 128)).collect();
        let mut images = Images::default();
        for turn in 0..3 {
            for brush in &brushes {
                images.next_frame_with_mip_lifetime(EXPERIMENTAL_MIP_LINGER_FRAMES);
                let source = images.source(&brush.image);
                let id = brush.image.data.id();
                let mip = images.mip_source_with_policy(id, &source, 2, BUDGET, true);
                assert!(mip.is_some(), "bounded LRU failed at turn={turn}");
                let used: usize = images.mips.values()
                    .map(|(p, _)| usize::from(p.width()) * usize::from(p.height()) * 4)
                    .sum();
                assert!(used <= BUDGET, "cache exceeded hard budget: {used}");
                assert!(images.mips.contains_key(&(id, 2)));
            }
        }
        assert!(!images.mips.contains_key(&(brushes[0].image.data.id(), 2)));
        assert!(images.mips.contains_key(&(brushes[15].image.data.id(), 2)));
    }

    #[test]
    fn optional_bilinear_is_applied_only_after_successful_prefilter() {
        let brush = test_brush(128, 128);
        let mut images = Images::default();
        let (base, _) = brush_to_paint_candidate_tuned(
            BrushRef::Image(brush.as_ref()), Composite::default(), &mut images,
            Affine::IDENTITY, Affine::IDENTITY, true, true,
        );
        let Brush::Image(base) = base else { panic!("image expected") };
        assert_eq!(base.sampler.quality, ImageQuality::High, "no mip, no downgrade");

        let (mipped, transform) = brush_to_paint_candidate_tuned(
            BrushRef::Image(brush.as_ref()), Composite::default(), &mut images,
            Affine::scale(1.0 / 8.0), Affine::IDENTITY, true, true,
        );
        let Brush::Image(mipped) = mipped else { panic!("image expected") };
        assert_eq!(mipped.sampler.quality, ImageQuality::Medium);
        assert_eq!(transform, Affine::scale(4.0));
        assert_eq!(brush.sampler.quality, ImageQuality::High, "original brush unchanged");

        let (disabled, transform) = brush_to_paint_candidate_tuned(
            BrushRef::Image(brush.as_ref()), Composite::default(), &mut images,
            Affine::scale(1.0 / 8.0), Affine::IDENTITY, false, true,
        );
        let Brush::Image(disabled) = disabled else { panic!("image expected") };
        assert_eq!(disabled.sampler.quality, ImageQuality::High);
        assert_eq!(transform, Affine::IDENTITY);
    }

    #[test]
    fn image_low_quality_retains_legacy_sampling() {
        let brush = test_brush(127, 129).with_quality(ImageQuality::Low);
        let mut images = Images::default();
        let (paint, transform) = brush_to_paint_candidate(
            BrushRef::Image(brush.as_ref()), Composite::default(), &mut images,
            Affine::scale(1.0 / 8.0), Affine::IDENTITY, true,
        );
        assert_eq!(transform, Affine::IDENTITY);
        let Brush::Image(image) = paint else { panic!("expected image") };
        let ImageSource::Pixmap(image) = image.image else { panic!("expected pixmap") };
        assert_eq!((image.width(), image.height()), (127, 129));
        assert!(images.mips.is_empty());
    }
