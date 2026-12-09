use masonry::app::RenderRoot;

use super::App;

impl App {
    pub fn probe_reader_active(&self) -> bool {
        matches!(&self.popup, Some(super::Popup::Reader(_)))
    }

    pub fn probe(&mut self, root: &mut RenderRoot, step: &crate::memory_probe::Step) {
        use crate::memory_probe::Step;
        match step {
            Step::OpenNote(path) => {
                self.open_in(root, path.clone(), true);
            }
            Step::OpenSettings => self.open_settings(root),
            Step::CloseSettings => {
                if let Some(super::Popup::Settings { dialog, menu }) = self.popup.take() {
                    if let Some(menu) = menu {
                        root.remove_layer(menu.layer);
                    }
                    crate::ui::dialog::close(root, dialog.layer);
                }
            }
            Step::OpenGraph => self.open_graph(root),
            Step::CloseTab => {
                self.close_active_tab(root);
            }
            Step::Same(path) => {
                self.open_in(root, path.clone(), false);
            }
            Step::Tab(index) => {
                if let Some(id) = self.tabs.tabs().get(*index).map(|t| t.id) {
                    self.tabs.select(id);
                    self.show_active(root);
                }
            }
            Step::Reader(_) | Step::CloseReader | Step::ReaderMove(_) | Step::ReaderMode(_) => self.probe_reader_action(root, step),
            Step::Scroll(_) | Step::Video | Step::Evict(_) => self.probe_note_action(root, step),
            Step::Wait | Step::Mark(_) | Step::Minimize(_) => {}
        }
    }

    fn probe_reader_action(&mut self, root: &mut RenderRoot, step: &crate::memory_probe::Step) {
        use crate::memory_probe::Step;
        match step {
            Step::Reader(path) => {
                let title = path.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
                self.open_reader(root, super::reader::Opening { file: path.clone(), page: None, title, initial: None, peek: false });
            }
            Step::CloseReader => {
                if let Some(super::Popup::Reader(state)) = self.popup.take() {
                    // Exercise the exact same teardown as the visible close button.
                    self.close_reader_layer(root, state);
                }
            }
            Step::ReaderMove(forward) => {
                if let Some(super::Popup::Reader(state)) = &self.popup {
                    root.edit_widget(state.layer, |mut w| {
                        crate::ui::reader::ReaderView::probe_move(&mut w.downcast(), *forward);
                    });
                }
            }
            Step::ReaderMode(scrolled) => {
                if let Some(super::Popup::Reader(state)) = &self.popup {
                    root.edit_widget(state.layer, |mut w| {
                        crate::ui::reader::ReaderView::probe_scrolled(&mut w.downcast(), *scrolled);
                    });
                }
            }
            _ => {}
        }
    }

    fn probe_note_action(&mut self, root: &mut RenderRoot, step: &crate::memory_probe::Step) {
        use crate::memory_probe::Step;
        match step {
            Step::Scroll(fraction) => {
                if let Some(ids) = &self.note_ids {
                    let scroll = ids.scroll;
                    scroll.edit(root, |mut area| crate::ui::scroll::ScrollArea::set_fraction(&mut area, *fraction));
                }
            }
            Step::Video => {
                if let Some(ids) = &self.note_ids {
                    ids.body.edit(root, |mut body| crate::ui::editor::TextEditor::probe_play(&mut body));
                }
            }
            Step::Evict(name) => {
                let embeds = name.contains("вставок");
                if let Some(ids) = &self.note_ids {
                    ids.body.edit(root, |mut body| crate::ui::editor::TextEditor::probe_evict(&mut body, embeds));
                }
            }
            _ => {}
        }
    }

    pub fn probe_reader_state(&self, root: &RenderRoot) -> Option<String> {
        let Some(super::Popup::Reader(state)) = &self.popup else { return None };
        root.get_widget(state.layer)
            .and_then(|widget| widget.downcast::<crate::ui::reader::ReaderView>())
            .map(|widget| widget.inner().probe_stats())
    }

    pub fn probe_stats(&self, root: &RenderRoot) -> String {
        let editor = self.note_ids.as_ref().and_then(|ids| root.get_widget(ids.body.id())).and_then(|w| w.downcast::<crate::ui::editor::TextEditor>().map(|e| e.inner().probe_stats()));
        format!("вкладок {} · текст заметки {:.1} МБ · {}\n", self.tabs.tabs().len(), crate::stats::mb(self.text.byte_len()),editor.unwrap_or_default())
    }
}
