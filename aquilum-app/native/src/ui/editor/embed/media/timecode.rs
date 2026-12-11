use super::{MediaOverlay, MediaView};
use masonry::core::{BrushIndex, PaintCtx, render_text};
use masonry::imaging::Painter;
use masonry::kurbo::{Affine, Rect};
use masonry::parley::style::StyleProperty;
use masonry::parley::{Alignment, AlignmentOptions, Layout};
use masonry::peniko::Color;
use std::cell::RefCell;

const SIZE: f32 = 11.0;
const MIN_WIDTH: f32 = 64.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Timecode {
    position: Option<u64>,
    duration: Option<u64>,
}

fn whole_seconds(value: f64) -> Option<u64> {
    (value.is_finite() && value >= 0.0).then(|| value.floor() as u64)
}

fn timestamp(seconds: Option<u64>) -> String {
    let Some(seconds) = seconds else {
        return "--:--".into();
    };
    let (hours, minutes, seconds) = (seconds / 3600, seconds / 60 % 60, seconds % 60);
    if hours > 0 {
        format!("{hours}:{minutes:02}:{seconds:02}")
    } else {
        format!("{minutes}:{seconds:02}")
    }
}

impl Timecode {
    fn new(position: f64, duration: f64) -> Self {
        let duration = (duration > 0.0).then(|| whole_seconds(duration)).flatten();
        let position = whole_seconds(position).map(|p| duration.map_or(p, |d| p.min(d)));
        Self { position, duration }
    }

    fn label(self) -> String {
        format!("{} / {}", timestamp(self.position), timestamp(self.duration))
    }
}

struct Cached {
    time: Timecode,
    width: f32,
    family: String,
    layout: Layout<BrushIndex>,
}

thread_local! {
    static LAYOUT: RefCell<Option<Cached>> = const { RefCell::new(None) };
}

fn layout_timecode(
    ctx: &mut PaintCtx<'_>,
    time: Timecode,
    width: f32,
    family: &str,
) -> Layout<BrushIndex> {
    let label = time.label();
    let (fonts, layouts) = ctx.text_contexts();
    let mut builder = layouts.ranged_builder(fonts, &label, 1.0, true);
    builder.push_default(StyleProperty::FontFamily(crate::ui::theme::ui_font(family)));
    builder.push_default(StyleProperty::FontSize(SIZE));
    let mut layout = builder.build(&label);
    layout.break_all_lines(Some(width));
    layout.align(Alignment::Center, AlignmentOptions::default());
    layout
}

impl MediaView {
    pub(crate) fn paint_timecode(
        &self,
        ctx: &mut PaintCtx<'_>,
        painter: &mut Painter<'_>,
        x: f64,
        y: f64,
        overlay: &MediaOverlay,
    ) {
        let Some(state) = overlay.video.as_ref() else {
            return;
        };
        if overlay.crop.is_some() || (!overlay.hovered && state.playing) {
            return;
        }
        let track = self.track();
        let width = track.width().floor() as f32;
        if width < MIN_WIDTH {
            return;
        }
        let time = Timecode::new(state.position, state.duration);
        let font = crate::ui::theme::ui_font_settings();
        let rect = Rect::new(track.x0 + x, self.controls().y0 + y + 1.0,
                             track.x0 + x + f64::from(width), track.center().y + y - 7.0);
        LAYOUT.with(|cache| {
            let mut cache = cache.borrow_mut();
            if cache.as_ref().is_none_or(|old| {
                old.time != time || old.width != width || old.family != font.family
            }) {
                *cache = Some(Cached {
                    time,
                    width,
                    layout: layout_timecode(ctx, time, width, &font.family),
                    family: font.family.clone(),
                });
            }
            let layout = &cache.as_ref().expect("timecode layout available").layout;
            if f64::from(layout.height()) > rect.height() {
                return;
            }
            painter.with_fill_clip(rect, |painter| {
                render_text(
                    painter,
                    Affine::translate((rect.x0, rect.y0)),
                    layout,
                    &[Color::WHITE.into()],
                    true,
                );
            });
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn short_and_long_timecodes() {
        assert_eq!(Timecode::new(0.9, 125.8).label(), "0:00 / 2:05");
        assert_eq!(Timecode::new(3661.9, 7322.0).label(), "1:01:01 / 2:02:02");
    }

    #[test]
    fn unknown_and_invalid_values() {
        assert_eq!(Timecode::new(13.0, 0.0).label(), "0:13 / --:--");
        assert_eq!(Timecode::new(f64::NAN, f64::INFINITY).label(), "--:-- / --:--");
        assert_eq!(Timecode::new(-1.0, 10.0).label(), "--:-- / 0:10");
        assert_eq!(Timecode::new(0.1, 0.5).label(), "0:00 / 0:00");
    }

    #[test]
    fn clamp_elapsed_to_known_duration() {
        assert_eq!(Timecode::new(60.0, 59.0).label(), "0:59 / 0:59");
        assert_eq!(Timecode::new(59.999, 60.0).label(), "0:59 / 1:00");
    }
}
