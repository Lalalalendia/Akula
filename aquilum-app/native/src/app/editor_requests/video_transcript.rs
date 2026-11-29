use super::{App, EditorCommand, Popup};
use crate::ui::settings::transcript::Editor;
use masonry::app::RenderRoot;
use masonry::kurbo::Point;
use std::path::PathBuf;

impl App {
    pub(super) fn video_transcript_request(
        &mut self,
        root: &mut RenderRoot,
        source: PathBuf,
        menu_at: Option<Point>,
    ) {
        if let Some(at) = menu_at {
            self.mount_editor_menu(
                root,
                at,
                vec![EditorCommand::VideoTranscript(source)],
                false,
                false,
            );
        } else {
            self.open_video_transcript(root, source);
        }
    }

    pub(super) fn open_video_transcript(&mut self, root: &mut RenderRoot, source: PathBuf) {
        let (layer, mut editor) = Editor::from_video(self.workspace.speech(), source);
        crate::app::ui_actions::mount_modal(root, layer, editor.layer());
        editor.poll(root);
        self.popup = Some(Popup::Transcript(Box::new(editor)));
    }
}
