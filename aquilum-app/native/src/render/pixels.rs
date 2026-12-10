// Pixel storage belongs to images, independent of the renderer and covers.
// Keep the original render-facing API backed by the same registry.
pub use crate::images::pixels::{brush, from_rgba, lookup, marker};

#[cfg(test)]
mod tests {
    use super::*;
    use masonry::peniko::ImageAlphaType;
    use std::sync::Arc;

    #[test]
    fn both_pixel_entry_points_share_backing_storage() {
        let color = vec![10, 20, 30, 255];
        let image = crate::images::pixels::from_rgba(
            color.clone(), 1, 1, ImageAlphaType::AlphaPremultiplied,
        ).unwrap();
        let id = image.image.data.id();
        let from_images = crate::images::pixels::lookup(id).unwrap();
        let from_render = lookup(id).unwrap();
        assert!(Arc::ptr_eq(&from_images, &from_render));
        assert_eq!(from_render.data_as_u8_slice(), color.as_slice());

        let second = from_rgba(color, 1, 1, ImageAlphaType::AlphaPremultiplied).unwrap();
        let second_id = second.image.data.id();
        assert!(Arc::ptr_eq(
            &lookup(second_id).unwrap(),
            &crate::images::pixels::lookup(second_id).unwrap(),
        ));
    }

    #[test]
    fn invalid_rgba_dimensions_and_lengths_are_rejected() {
        for (data, w, h) in [
            (vec![], 0, 1),
            (vec![0; 4], u32::from(u16::MAX) + 1, 1),
            (vec![0; 3], 1, 1),
        ] {
            assert!(from_rgba(data, w, h, ImageAlphaType::AlphaPremultiplied).is_none());
        }
    }
}
