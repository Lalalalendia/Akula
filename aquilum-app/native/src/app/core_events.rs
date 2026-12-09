use super::*;

#[derive(Default)]
struct CoreChanges {
    title: bool,
    links_changed: bool,
    history_changed: bool,
    changed: Vec<PathBuf>,
    edited: Vec<PathBuf>,
    rescan: bool,
    navigations: Vec<Navigation>,
}

impl App {
    pub fn on_core_events(&mut self, root: &mut RenderRoot) -> bool {
        let mut title = self.poll_ui_events(root);
        let CoreChanges { title: event_title, links_changed, history_changed, changed, edited, rescan, navigations } = self.drain_core_changes(root);
        title |= event_title;
        if rescan || !changed.is_empty() || !edited.is_empty() {
            let touched: Vec<PathBuf> = changed.iter().chain(&edited).cloned().collect();
            if let Some(embeds) = &self.embeds {
                embeds.forget_paths(&touched);
            }
            if let Some(note) = self.note.as_mut().filter(|n| rescan || touched.iter().any(|p| n.is(p))) {
                note.request_reload(Arc::clone(&self.workspace.wake));
            }
        }
        if rescan {
            self.tree.reload(root);
            let vault: Vec<PathBuf> = self.tree.root().map(Path::to_path_buf).into_iter().collect();
            title |= self.close_missing_tabs(root, &vault);
        } else if !changed.is_empty() {
            self.tree.paths_changed(root, &changed);
            title |= self.close_missing_tabs(root, &changed);
        }
        // A worker's wake brings results here; a superseded tab, local edit,
        // or newer filesystem event may discard them before the UI is touched.
        if let Some(text) = self.note.as_mut().and_then(|note| note.take_reload(&self.workspace.wake)) {
            self.set_text(root, text);
        }
        for navigation in navigations {
            title |= match navigation {
                Navigation::Note { path, disposition } => self.open_in(root, PathBuf::from(path), matches!(disposition, Disposition::NewTab)),
                Navigation::Workspace { path } => self.switch_workspace(root, PathBuf::from(path)).title,
            };
        }
        if links_changed && self.panel_mode() != crate::links::Mode::History {
            self.request_panel(root);
        }
        if history_changed && self.panel_mode() == crate::links::Mode::History && self.panel_visible() {
            self.load_history(root);
        }
        title
    }

    fn poll_ui_events(&mut self, root: &mut RenderRoot) -> bool {
        let mut title = false;
        while let Ok(picked) = self.picked_rx.try_recv() {
            title |= self.on_picked(root, picked);
        }
        self.on_transfer_picked(root);
        self.refresh_covers(root);
        let requests = self.embeds.as_ref().map(embeds::Embeds::take_requests).unwrap_or_default();
        for request in requests {
            title |= self.on_editor_request(root, request);
        }
        if self.embeds.as_ref().is_some_and(embeds::Embeds::take_changed)
            && let Some(ids) = &self.note_ids
        {
            ids.body.edit(root, |mut body| crate::ui::editor::TextEditor::refresh_embeds(&mut body));
        }
        self.tree.poll(root);
        self.on_panel_results(root);
        self.on_search_results(root);
        self.on_home_resolved(root);
        self.on_link_titles(root);
        self.on_graph_results(root);
        self.poll_update_and_server_probe(root);
        self.on_retention_done(root);
        #[cfg(feature = "dropbox-readonly-preview")] self.poll_dropbox_settings(root); #[cfg(feature = "yandex-disk-readonly-preview")] self.poll_yandex_disk_settings(root);
        self.poll_find(root);
        title
    }

    fn drain_core_changes(&mut self, root: &mut RenderRoot) -> CoreChanges {
        let mut batch = CoreChanges::default();
        for event in self.workspace.drain_events() {
            match event {
                CoreEvent::Navigate(navigation) => batch.navigations.push(navigation),
                CoreEvent::WorkspaceRescanned => batch.rescan = true,
                CoreEvent::WorkspaceChanged(paths) => batch.changed.extend(paths.into_iter().map(PathBuf::from)),
                CoreEvent::ContentChanged(paths) => batch.edited.extend(paths.into_iter().map(PathBuf::from)),
                CoreEvent::LinksChanged(_) => {
                    batch.links_changed = true;
                    if let Some(embeds) = &self.embeds {
                        embeds.forget_queries();
                    }
                    self.refresh_home();
                    self.graph_links_changed();
                }
                CoreEvent::NoteHistoryChanged(changed) => {
                    batch.history_changed |= self.tabs.active().path.as_deref() == Some(Path::new(&changed.path));
                }
                CoreEvent::NoteHistorySaveFailed(failure) => {
                    report!("история {} не сохранена ({}): {}", failure.path, failure.action, failure.message);
                    // A partial version/name mutation may have reached disk.
                    // Refresh the active history panel, but do not claim that
                    // the primary note is unsaved or history is persisted.
                    batch.history_changed |= self.tabs.active().path.as_deref() == Some(Path::new(&failure.path));
                }
                CoreEvent::NoteHistoryMoveFailed(failure) => {
                    report!(
                        "документ перенесён, но история {} -> {} не перенесена ({}): {}; требуется повтор переноса/проверка",
                        failure.from, failure.to, failure.action, failure.message
                    );
                    // The primary file relocation completed. Do not report a
                    // failed main move; history can be split across both paths.
                    batch.history_changed |= self.tabs.active().path.as_deref().is_some_and(|active| {
                        active == Path::new(&failure.from) || active == Path::new(&failure.to)
                    });
                }
                CoreEvent::NotesRelocated(relocation) => {
                    for moved in &relocation.moves {
                        self.follow_move(root, Path::new(&moved.from), Path::new(&moved.to));
                        batch.changed.push(PathBuf::from(&moved.from));
                        batch.changed.push(PathBuf::from(&moved.to));
                    }
                    let removed: Vec<PathBuf> = relocation.removed.iter().map(PathBuf::from).collect();
                    batch.title |= !relocation.moves.is_empty() | self.close_missing_tabs(root, &removed);
                    batch.changed.extend(removed);
                }
                _ => {}
            }
        }
        batch
    }

    pub(super) fn on_update(&mut self, root: &mut RenderRoot) {
        use crate::updater::Status;
        let status = self.updater.status();
        if status != self.update_shown {
            self.update_shown = status.clone();
            let splash = match &status {
                Status::Downloading { done, total, .. } => Some((false, total.filter(|t| *t > 0).map(|t| *done as f64 * 100.0 / t as f64))),
                Status::Ready(_) | Status::Installing => Some((true, None)),
                _ => None,
            };
            match (splash, self.update_layer) {
                (Some((installing, percent)), Some(layer)) => {
                    root.edit_widget(layer, |mut w| crate::ui::update::UpdateSplash::set(&mut w.downcast(), installing, percent));
                }
                (Some((installing, percent)), None) => {
                    let widget = crate::ui::update::UpdateSplash::new(installing, percent);
                    self.update_layer = Some(widget.id());
                    root.add_layer(widget, Point::ORIGIN);
                }
                (None, Some(layer)) => {
                    root.remove_layer(layer);
                    self.update_layer = None;
                }
                (None, None) => {}
            }
            if let Some(Popup::Settings { dialog, .. }) = &self.popup
                && dialog.section == crate::ui::settings::schema::Section::System
            {
                self.refresh_settings(root);
            }
        }
        if let Some(payload) = self.updater.take_ready(&self.workspace.data_dir) {
            let _ = root.redraw();
            if let Err(error) = crate::updater::apply(&payload, || self.shutdown()) {
                report!("обновление не установлено: {error}");
                self.updater.fail(error);
            }
        }
    }
}
