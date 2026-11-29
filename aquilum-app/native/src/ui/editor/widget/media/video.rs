use super::*;
use std::path::PathBuf;

impl TextEditor {
    pub(in crate::ui::editor::widget) fn media_context(
        &self,
        ctx: &mut EventCtx<'_>,
        point: Point,
    ) -> bool {
        let source = self
            .media_under(point)
            .and_then(|(start, _)| self.media_view(start))
            .and_then(|view| view.transcript_source());
        let Some(source) = source else { return false };
        self.request(Request::VideoTranscript {
            source: source.to_owned(),
            menu_at: Some(ctx.window_transform() * point),
        });
        ctx.set_handled();
        true
    }

    pub(super) fn toggle_video(
        &mut self,
        ctx: &mut EventCtx<'_>,
        path: Option<PathBuf>,
        src: String,
    ) {
        if let Some(path) = path {
            #[cfg(all(
                windows,
                any(feature = "video-ui-e2e", feature = "video-tools-gui-e2e")
            ))]
            crate::video::ui_acceptance::mark("CLICK_LOCAL_PLAY_ATTEMPT");
            if crate::video::toggle(&path) {
                #[cfg(all(
                    windows,
                    any(feature = "video-ui-e2e", feature = "video-tools-gui-e2e")
                ))]
                crate::video::ui_acceptance::mark("CLICK_LOCAL_PLAY");
                self.videos.add(path);
                ctx.request_anim_frame();
            } else {
                self.request(Request::Open {
                    target: path.to_string_lossy().into_owned(),
                    wiki: false,
                    new_tab: false,
                });
            }
        } else if crate::video::youtube::video_id(&src).is_some() {
            // Remote preview opens the URL; no implicit download.
            self.request(Request::Open {
                target: src,
                wiki: false,
                new_tab: false,
            });
        }
    }
}
