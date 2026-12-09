use super::*;

fn edge_at(position: winit::dpi::PhysicalPosition<f64>, size: winit::dpi::PhysicalSize<u32>, scale: f64) -> Option<ResizeDirection> {
    let border = RESIZE_BORDER * scale;
    let corner = border * 2.0;
    let (w, h) = (f64::from(size.width), f64::from(size.height));
    let (x, y) = (position.x, position.y);
    let left = x < border;
    let right = x > w - border;
    let top = y < border;
    let bottom = y > h - border;
    let near_left = x < corner;
    let near_right = x > w - corner;
    let near_top = y < corner;
    let near_bottom = y > h - corner;
    first_direction([
        ((top && near_left) || (left && near_top), ResizeDirection::NorthWest),
        ((top && near_right) || (right && near_top), ResizeDirection::NorthEast),
        ((bottom && near_left) || (left && near_bottom), ResizeDirection::SouthWest),
        ((bottom && near_right) || (right && near_bottom), ResizeDirection::SouthEast),
    ]).or_else(|| first_direction([
        (top, ResizeDirection::North),
        (bottom, ResizeDirection::South),
        (left, ResizeDirection::West),
        (right, ResizeDirection::East),
    ]))
}

fn first_direction<const N: usize>(candidates: [(bool, ResizeDirection); N]) -> Option<ResizeDirection> {
    candidates.into_iter().find_map(|(matched, direction)| matched.then_some(direction))
}

impl Host {
    pub(super) fn update_resize_edge(&mut self, position: winit::dpi::PhysicalPosition<f64>) {
        let window = self.window();
        let edge = if native_frame() || window.is_maximized() { None } else { edge_at(position, window.surface_size(), window.scale_factor()) };
        if edge != self.resize_edge {
            self.resize_edge = edge;
            let cursor = edge.map_or(self.cursor, CursorIcon::from);
            self.window().set_cursor(cursor.into());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use winit::dpi::{PhysicalPosition, PhysicalSize};

    #[test]
    fn corner_priority_and_strict_scaled_borders() {
        let size = PhysicalSize::new(100, 100);
        assert_eq!(edge_at(PhysicalPosition::new(11.0, 20.0), size, 2.0), Some(ResizeDirection::NorthWest));
        assert_eq!(edge_at(PhysicalPosition::new(12.0, 50.0), size, 2.0), None);
        assert_eq!(edge_at(PhysicalPosition::new(11.0, 50.0), size, 2.0), Some(ResizeDirection::West));
        assert_eq!(edge_at(PhysicalPosition::new(89.0, 89.0), size, 2.0), Some(ResizeDirection::SouthEast));
        assert_eq!(edge_at(PhysicalPosition::new(5.0, 5.0), PhysicalSize::new(8, 8), 1.0), Some(ResizeDirection::NorthWest));
    }
}
