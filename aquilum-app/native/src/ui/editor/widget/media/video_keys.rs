use super::*;
use crate::ui::keymap::{self, Command, Scope};
use masonry::core::keyboard::KeyboardEvent;
use std::path::Path;

fn seek_fraction(state: &crate::video::State, seconds: f64) -> Option<f64> {
    let (position, duration) = (state.position, state.duration);
    if !position.is_finite() || !duration.is_finite() || duration <= 0.0 || !seconds.is_finite() {
        return None;
    }
    Some((position.clamp(0.0, duration) + seconds).clamp(0.0, duration) / duration)
}

fn seek_seconds(command: Command) -> Option<f64> {
    match command {
        Command::VideoBack => Some(-5.0),
        Command::VideoForward => Some(5.0),
        Command::VideoBackLong => Some(-10.0),
        Command::VideoForwardLong => Some(10.0),
        _ => None,
    }
}

impl TextEditor {
    pub(super) fn focus_video_keyboard(&mut self, start: usize) {
        self.media.keyboard_video = self
            .media_view(start)
            .and_then(MediaView::transcript_source)
            .filter(|path| self.videos.has(path) && crate::video::state(path).is_some())
            .map(|path| (start, path.to_owned()));
        if self.media.keyboard_video.is_some() {
            self.media.selected = None;
        }
    }

    pub(in crate::ui::editor::widget) fn clear_video_keyboard(&mut self) -> bool {
        self.media.keyboard_video.take().is_some()
    }

    fn video_keyboard_target(&self) -> Option<(usize, &Path)> {
        let (start, path) = self.media.keyboard_video.as_ref()?;
        if self.doc.source == Some(*start) || self.media.crop.is_some() {
            return None;
        }
        let paragraph = self.doc.paragraph(self.doc.at_offset(*start));
        if !matches!(paragraph.fold, Fold::Head | Fold::Above) {
            return None;
        }
        let current = self.media_view(*start)?.transcript_source()?;
        (current == path.as_path() && self.videos.has(current) && crate::video::state(current).is_some())
            .then_some((*start, current))
    }

    pub(super) fn video_keyboard_selected(&self, start: usize) -> bool {
        self.media.keyboard_video.as_ref().is_some_and(|(target, _)| *target == start)
            && self.video_keyboard_active()
    }

    pub(in crate::ui::editor::widget) fn video_keyboard_active(&self) -> bool {
        self.video_keyboard_target().is_some()
    }

    pub(in crate::ui::editor::widget) fn video_key(
        &mut self,
        ctx: &mut EventCtx<'_>,
        event: &KeyboardEvent,
    ) -> bool {
        if self.media.keyboard_video.is_none() {
            return false;
        }
        if !ctx.is_focus_target() || !self.laid_out() || self.compose.is_some() || event.is_composing {
            self.clear_video_keyboard();
            ctx.request_render();
            return false;
        }
        let Some((_, path)) = self.video_keyboard_target() else {
            self.clear_video_keyboard();
            ctx.request_render();
            return false;
        };
        if keymap::command(&[Scope::Global], &event.key, event.modifiers).is_some() {
            self.clear_video_keyboard();
            ctx.request_render();
            return false;
        }
        let command = keymap::command(&[Scope::Video], &event.key, event.modifiers);
        if event.state == KeyState::Down && !event.repeat {
            match command {
                Some(Command::Close) => {
                    self.clear_video_keyboard();
                }
                Some(Command::VideoToggle) => {
                    crate::video::toggle(path);
                    ctx.request_anim_frame();
                }
                Some(command) => {
                    if let Some(fraction) = seek_seconds(command)
                        .and_then(|seconds| seek_fraction(&crate::video::state(path)?, seconds))
                    {
                        crate::video::seek(path, fraction);
                        ctx.request_anim_frame();
                    }
                }
                // Do not type into the old caret or delete Markdown while
                // the playback surface is selected. Escape or a click
                // outside the player returns to the ordinary editor.
                None => {}
            }
        }
        ctx.set_handled();
        ctx.request_render();
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use masonry::core::keyboard::Modifiers;

    #[test]
    fn relative_seek_clamps_and_rejects_invalid_duration() {
        let mut state = crate::video::State { position: 4.0, duration: 20.0, ..Default::default() };
        assert_eq!(seek_fraction(&state, -5.0), Some(0.0));
        assert_eq!(seek_fraction(&state, 10.0), Some(0.7));
        assert_eq!(seek_fraction(&state, 100.0), Some(1.0));
        state.duration = 0.0;
        assert_eq!(seek_fraction(&state, 5.0), None);
        state.duration = 20.0;
        state.position = f64::NAN;
        assert_eq!(seek_fraction(&state, 5.0), None);
        state.position = 2.0;
        state.duration = f64::INFINITY;
        assert_eq!(seek_fraction(&state, 5.0), None);
    }

    #[test]
    fn video_seek_bindings_are_scoped_and_have_distinct_steps() {
        let editor = [Scope::Text, Scope::Editor, Scope::Navigation];
        for (key, modifiers, expected) in [
            (NamedKey::ArrowLeft, Modifiers::empty(), -5.0),
            (NamedKey::ArrowRight, Modifiers::empty(), 5.0),
            (NamedKey::ArrowLeft, Modifiers::SHIFT, -10.0),
            (NamedKey::ArrowRight, Modifiers::SHIFT, 10.0),
        ] {
            let key = Key::Named(key);
            assert_eq!(keymap::command(&editor, &key, modifiers), None);
            assert_eq!(keymap::command(&[Scope::Video], &key, modifiers).and_then(seek_seconds), Some(expected));
        }
        let space = Key::Character(" ".into());
        assert_eq!(keymap::command(&editor, &space, Modifiers::empty()), None);
        assert_eq!(keymap::command(&[Scope::Video], &space, Modifiers::empty()), Some(Command::VideoToggle));
        assert_eq!(keymap::command(&[Scope::Video], &Key::Named(NamedKey::Escape), Modifiers::empty()), Some(Command::Close));
        assert_eq!(keymap::command(&[Scope::Video], &Key::Named(NamedKey::Delete), Modifiers::empty()), None);
    }
}
