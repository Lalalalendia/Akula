use super::{BAR_GAP, BAR_PAD, BUTTON, INSET, MediaHit, MediaOverlay, MediaView, SEPARATOR};
use crate::ui::icons::{self, Icon};
use crate::ui::menu::box_shadow;
use crate::ui::theme;
use masonry::imaging::Painter;
use masonry::kurbo::{Point, Rect, RoundedRect, Stroke, Vec2};
use masonry::parley::Alignment;

const BAR_RADIUS: f64 = 8.0;
const BUTTON_RADIUS: f64 = 6.0;
const ICON: f64 = 16.0;
const ICON_STROKE: f64 = 1.6;

fn icon_for(view: &MediaView, hit: MediaHit) -> Icon {
    match hit {
        MediaHit::Zoom => icons::ZOOM_IN,
        MediaHit::Crop => icons::CROP,
        MediaHit::Source => icons::CODE_XML,
        MediaHit::Download => icons::DOWNLOAD,
        MediaHit::Transcript => icons::FILE_TEXT,
        _ => match view.line.params.align {
            Alignment::Start | Alignment::Left => icons::ALIGN_LEFT,
            Alignment::End | Alignment::Right => icons::ALIGN_RIGHT,
            _ => icons::ALIGN_CENTER,
        },
    }
}

impl MediaView {
    fn buttons(&self) -> Vec<Option<MediaHit>> {
        if crate::video::youtube::video_id(&self.line.src).is_some() {
            let mut buttons = vec![Some(MediaHit::Source)];
            let action = if self.path.is_some() {
                MediaHit::Transcript
            } else {
                MediaHit::Download
            };
            buttons.extend([None, Some(action)]);
            return buttons;
        }
        let mut out = Vec::new();
        if !self.video {
            out.extend([Some(MediaHit::Zoom), None]);
        }
        out.extend([
            Some(MediaHit::Align),
            None,
            Some(MediaHit::Crop),
            None,
            Some(MediaHit::Source),
        ]);
        if self.transcript_source().is_some() {
            out.extend([None, Some(MediaHit::Transcript)]);
        }
        out
    }
    pub(super) fn toolbar_width(&self) -> f64 {
        let items = self.buttons();
        let widths: f64 = items
            .iter()
            .map(|b| if b.is_some() { BUTTON } else { SEPARATOR })
            .sum();
        widths + BAR_GAP * (items.len() - 1) as f64 + BAR_PAD * 2.0
    }
    pub fn toolbar(&self) -> Rect {
        let w = self.toolbar_width();
        Rect::new(
            self.frame.x1 - INSET - w,
            self.frame.y0 + INSET,
            self.frame.x1 - INSET,
            self.frame.y0 + INSET + BUTTON + BAR_PAD * 2.0,
        )
    }

    pub fn toolbar_items(&self) -> Vec<(Option<MediaHit>, Rect)> {
        let bar = self.toolbar();
        let mut x = bar.x0 + BAR_PAD;
        let y = bar.y0 + BAR_PAD;
        self.buttons()
            .into_iter()
            .map(|b| {
                let w = if b.is_some() { BUTTON } else { SEPARATOR };
                let rect = if b.is_some() {
                    Rect::new(x, y, x + w, y + BUTTON)
                } else {
                    Rect::new(x, bar.center().y - 8.0, x + w, bar.center().y + 8.0)
                };
                x += w + BAR_GAP;
                (b, rect)
            })
            .collect()
    }

    pub(super) fn paint_toolbar(
        &self,
        painter: &mut Painter<'_>,
        at: Vec2,
        overlay: &MediaOverlay,
    ) {
        let tm = theme::current();
        {
            let bar = RoundedRect::from_rect(self.toolbar() + at, BAR_RADIUS);
            box_shadow(painter, bar, tm.shadow_action);
            painter.fill(bar, tm.bg_scrim).draw();
            painter
                .stroke(
                    RoundedRect::from_rect((self.toolbar() + at).inset(-0.5), BAR_RADIUS),
                    &Stroke::new(1.0),
                    tm.border_contrast_inverse,
                )
                .draw();
            for (button, rect) in self.toolbar_items() {
                let rect = rect + at;
                match button {
                    None => painter
                        .fill(RoundedRect::from_rect(rect, 2.0), tm.icon_quiet)
                        .draw(),
                    Some(hit) => {
                        let active = overlay.hover == Some(hit)
                            || (hit == MediaHit::Crop && overlay.crop.is_some());
                        if active {
                            painter
                                .fill(
                                    RoundedRect::from_rect(rect, BUTTON_RADIUS),
                                    tm.bg_surface_overlay,
                                )
                                .draw();
                        }
                        let color = if active {
                            tm.icon_primary
                        } else {
                            tm.icon_secondary
                        };
                        let origin = Point::new(
                            rect.x0 + (BUTTON - ICON) / 2.0,
                            rect.y0 + (BUTTON - ICON) / 2.0,
                        );
                        icon_for(self, hit).draw(painter, origin, ICON, ICON_STROKE, color);
                    }
                }
            }
            if crate::video::youtube::video_id(&self.line.src).is_some() {
                return;
            }
            let grip = RoundedRect::from_rect(self.grip() + at, BUTTON_RADIUS);
            box_shadow(painter, grip, tm.shadow_action);
            painter.fill(grip, tm.bg_scrim).draw();
            if overlay.hover == Some(MediaHit::Grip) {
                painter.fill(grip, tm.bg_surface_overlay).draw();
            }
            let g = self.grip() + at;
            icons::MOVE_DIAGONAL.draw(
                painter,
                Point::new(g.x0 + (BUTTON - ICON) / 2.0, g.y0 + (BUTTON - ICON) / 2.0),
                ICON,
                ICON_STROKE,
                tm.icon_muted,
            );
        }
    }
}
