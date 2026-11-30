use super::*;
impl App {
    /// Действие виджета; `window` — размер окна в логических пикселях (для меню у края).
    pub fn on_action(&mut self, root: &mut RenderRoot, id: WidgetId, action: ErasedAction, window: Size) -> Outcome {
        if action.downcast_ref::<DialogAnswer>() == Some(&DialogAnswer::Closed) {
            if matches!(self.popup, Some(Popup::Recovery(_) | Popup::RenameFailed { .. } | Popup::StudyPreview { .. } | Popup::StudyTypedEntry { .. } | Popup::StudyTypedResult { .. } | Popup::AnnotationExplanation { .. })) { return self.on_popup_action(root, id, &action); }
            root.remove_layer(id); return Outcome::default();
        }
        if self.on_suggest_pick(root, id, &action) || self.on_find_action(root, id, &action) || self.on_sash(root, id, &action) {
            return Outcome::default();
        }
        if matches!(self.popup, Some(Popup::Transcript(_))) { return self.on_standalone_transcript_action(root, id, &action); }
        if matches!(self.popup, Some(Popup::Settings { .. })) { return self.on_settings_action(root, id, &action); }
        if matches!(self.popup, Some(Popup::Reader(_))) {
            return self.on_reader_action(root, id, &action);
        }
        if matches!(self.popup, Some(Popup::Search(_))) {
            return self.on_search_action(root, id, &action);
        }
        if matches!(self.popup, Some(Popup::Templates(_))) {
            return self.on_templates_action(root, id, &action);
        }
        if matches!(self.popup, Some(Popup::Workspaces(_))) {
            return self.on_workspaces_action(root, id, &action);
        }
        if matches!(self.popup, Some(Popup::Transfers(_))) {
            return self.on_transfer_action(root, id, &action);
        }
        if self.popup.is_some() {
            return self.on_popup_action(root, id, &action);
        }
        #[cfg(all(windows, feature = "music-control-preview"))]
        if self.on_music_mini_action(root,id,&action){return Outcome::default();}
        if self.on_canvas_action(root, id, &action) { return Outcome::default(); }
        if self.is_graph_widget(id) {
            let title = self.on_graph_action(root, id, &action);
            return Outcome { title, ..Outcome::default() };
        }
        if let Some(outcome) = self.on_panel_action(root, id, &action) {
            return outcome;
        }
        if let Some(outcome) = self.on_history_action(root, id, &action) {
            return outcome;
        }
        if let Some(outcome) = self.on_book_action(root, id, &action) {
            return outcome;
        }
        if let Some(outcome) = self.on_note_action(root, id, &action) {
            return outcome;
        }
        if let Some(titlebar) = action.downcast_ref::<TitlebarAction>() {
            return self.on_titlebar(root, titlebar, window);
        }
        if self.is_tab_rename_field(id) {
            match action.downcast_ref::<TextAction>() {
                Some(TextAction::Entered(text)) => self.finish_tab_rename(root, Some(text)),
                Some(TextAction::Cancelled) => self.cancel_tab_rename(root),
                _ => {}
            }
            return Outcome { title: matches!(action.downcast_ref::<TextAction>(), Some(TextAction::Entered(_))), ..Outcome::default() };
        }
        if self.renaming_tab.is_some() && action.downcast_ref::<TextAction>().is_none() {
            self.finish_tab_rename(root, None);
        }
        if let Some(chrome) = &self.chrome
            && action.downcast_ref::<Pressed>().is_some()
        {
            #[cfg(all(windows, feature = "music-control-preview"))] if id == chrome.music_button { self.open_music(root); return Outcome::default(); }
            if id == chrome.new_tab {
                return self.new_tab(root);
            }
            if id == chrome.close_tab {
                return self.close_active_tab(root);
            }
            if id == chrome.create_note {
                let title = self.create_note_titled(root, None);
                return Outcome { title, ..Outcome::default() };
            }
            if id == chrome.open_file {
                self.open_search(root);
                return Outcome::default();
            }
            if id == chrome.workspaces {
                self.open_workspaces(root);
                return Outcome::default();
            }
            if id == chrome.open_vault {
                return self.pick_workspace(root);
            }
            #[cfg(feature = "dicom-preview")]
            {
                if chrome.dicom_no_vault_folder == Some(id)
                    || chrome.dicom_new_tab_folder == Some(id) {
                    self.pick_dicom_source(true);
                    return Outcome::default();
                }
                if chrome.dicom_no_vault_file == Some(id)
                    || chrome.dicom_new_tab_file == Some(id) {
                    self.pick_dicom_source(false);
                    return Outcome::default();
                }
            }
        }
        let title = self.on_main_action(root, id, &action, window);
        Outcome { title, ..Outcome::default() }
    }
}
