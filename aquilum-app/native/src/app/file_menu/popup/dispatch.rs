mod dialog;
use super::*;

impl App {
    pub(in crate::app) fn on_popup_action(&mut self, root: &mut RenderRoot, id: WidgetId, action: &ErasedAction) -> Outcome {
        match self.popup.take() {
            Some(Popup::FileMenu { layer, targets, clicked, tab }) =>
                return self.on_file_menu_action(root, layer, targets, clicked, tab, action),
            Some(Popup::Recovery(prompt)) => return self.on_note_recovery_action(root, id, action, prompt),
            Some(popup @ (Popup::PdfImport { .. } | Popup::RenameFailed { .. }
                | Popup::PdfNotice { .. } | Popup::Delete { .. })) =>
                self.on_file_dialog_action(root, id, action, popup),
            Some(Popup::VersionMenu { layer, index, commands }) => self.on_version_menu(root, layer, index, commands, action),
            Some(Popup::TableMenu { layer, commands }) => self.on_table_menu(root, layer, commands, action),
            Some(popup @ (Popup::StudyQuestion { .. }
                | Popup::StudyAnswer { .. }
                | Popup::StudyPreview { .. }
                | Popup::StudyAddQuestion { .. }
                | Popup::StudyAddAnswer { .. }
                | Popup::StudyAddCollection { .. }
                | Popup::StudyNewCollection { .. }
                | Popup::StudyManage { .. }
                | Popup::StudyRename { .. }
                | Popup::StudyDelete { .. }
                | Popup::StudyPicker { .. }
                | Popup::StudyCard { .. }
                | Popup::StudyChoice { .. }
                | Popup::StudyChoiceResult { .. }
                | Popup::StudyMatchQuestion { .. }
                | Popup::StudyMatchAnswer { .. }
                | Popup::StudyMatchFeedback { .. }
                | Popup::StudyTypedEntry { .. }
                | Popup::StudyTypedResult { .. })) =>
                self.on_study_popup_action(root, id, action, popup),
            Some(Popup::EditorMenu { layer, commands }) => self.on_editor_menu(root, layer, commands, action), Some(Popup::AnnotationColors { layer, pending }) => self.on_annotation_colors(root, layer, pending, action), Some(Popup::AnnotationExplanation { dialog, field, placeholder, pending, value }) => self.on_annotation_explanation(root, id, dialog, field, placeholder, pending, value, action),
            Some(Popup::NoteActionsMenu { layer }) => return self.on_note_actions_menu(root, layer, action),
            Some(popup @ (Popup::SortMenu { .. } | Popup::TabsMenu { .. } | Popup::Viewer { .. })) =>
                return self.on_selector_popup_action(root, id, action, popup),
            Some(popup @ (Popup::Settings { .. } | Popup::Search(_) | Popup::Transcript(_) | Popup::Templates(_) | Popup::Workspaces(_) | Popup::Reader(_) | Popup::Transfers(_))) => self.popup = Some(popup),
            #[cfg(all(windows, feature = "music-control-preview"))] Some(Popup::Music(popup)) => self.on_music_action(root,id,action,popup),
            None => {}
        }
        Outcome::default()
    }

    fn on_file_menu_action(&mut self, root: &mut RenderRoot, layer: WidgetId,
        targets: Vec<PathBuf>, clicked: PathBuf, tab: Option<Uuid>, action: &ErasedAction) -> Outcome {
        let Some(choice) = action.downcast_ref::<MenuChoice>() else {
            self.popup = Some(Popup::FileMenu { layer, targets, clicked, tab });
            return Outcome::default();
        };
        if let MenuChoice::Hover(index) = choice {
            root.edit_widget(layer, |mut menu| Menu::show_sub(&mut menu.downcast(), clicked.is_dir() && *index == MENU_COLOR));
            self.popup = Some(Popup::FileMenu { layer, targets, clicked, tab });
            return Outcome::default();
        }
        if let MenuChoice::Item(_) | MenuChoice::Sub(_) = choice {
            root.remove_layer(layer);
        }
        #[cfg(feature = "dicom-preview")]
        let protect = readonly_dicom_target(&clicked, &targets);
        #[cfg(not(feature = "dicom-preview"))]
        let protect = false;
        if let Some(outcome) = self.on_preview_menu_choice(root, choice, targets.len(), &clicked, tab) {
            return outcome;
        }
        match choice {
            MenuChoice::Sub(index) => {
                let folders: Vec<PathBuf> = targets.into_iter().filter(|path| path.is_dir()).collect();
                self.tree.set_color(root, &folders, index.checked_sub(1).and_then(|at| palette::NAMES.get(at).copied()));
            }
            MenuChoice::Item(MENU_DUPLICATE) if !protect => file_ops::duplicate_all(&self.workspace.core, targets),
            MenuChoice::Item(MENU_DELETE) if !protect => self.confirm_delete(root, targets),
            MenuChoice::Item(MENU_CLOSE) if let Some(tab) = tab => {
                self.tabs.close(tab);
                self.show_active(root);
                return Outcome { title: true, ..Outcome::default() };
            }
            MenuChoice::Item(MENU_RENAME) if tab.is_some() && !protect => self.start_tab_rename(root, &clicked),
            MenuChoice::Item(MENU_RENAME) if !protect => self.tree.start_rename(root, clicked),
            MenuChoice::Item(_) | MenuChoice::Dismissed | MenuChoice::Hover(_) => {}
        }
        Outcome::default()
    }

    fn on_preview_menu_choice(&mut self, root: &mut RenderRoot, choice: &MenuChoice,
        targets_len: usize, clicked: &Path, tab: Option<Uuid>) -> Option<Outcome> {
        #[cfg(feature = "dicom-preview")]
        if let Some(outcome) = self.on_dicom_menu_choice(root, choice, targets_len, clicked, tab) {
            return Some(outcome);
        }
        match choice {
            MenuChoice::Item(MENU_PDF_PICK) if tab.is_none() && clicked.is_dir() => {
                self.pick_pdf_file();
            }
            MenuChoice::Item(MENU_PDF_PREVIEW) if tab.is_none()
                && targets_len == 1 && pdf_preview::is_pdf_path(clicked) => {
                self.prompt_pdf_preview(root, clicked.to_path_buf());
            }
            _ => return None,
        }
        Some(Outcome::default())
    }

    #[cfg(feature = "dicom-preview")]
    fn on_dicom_menu_choice(&mut self, root: &mut RenderRoot, choice: &MenuChoice,
        targets_len: usize, clicked: &Path, tab: Option<Uuid>) -> Option<Outcome> {
        match choice {
            MenuChoice::Item(MENU_DICOM_OPEN) if tab.is_none() && targets_len == 1 && clicked.is_dir() => {
                if self.open_dicom_external(root, clicked.to_path_buf()) {
                    return Some(Outcome { title: true, ..Outcome::default() });
                }
            }
            MenuChoice::Item(MENU_DICOM_PICK_FOLDER) if tab.is_none() && clicked.is_dir() => {
                self.pick_dicom_source(true);
            }
            MenuChoice::Item(MENU_DICOM_PICK_FILE) if tab.is_none() && clicked.is_dir() => {
                self.pick_dicom_source(false);
            }
            MenuChoice::Item(MENU_DICOM_FILE) if tab.is_none() && !clicked.is_dir() && crate::dicom::is_candidate(clicked) => {
                if self.open_dicom_external(root, clicked.to_path_buf()) {
                    return Some(Outcome { title: true, ..Outcome::default() });
                }
            }
            _ => return None,
        }
        Some(Outcome::default())
    }

    fn on_file_dialog_action(&mut self, root: &mut RenderRoot, id: WidgetId, action: &ErasedAction, popup: Popup) {
        match popup {
            Popup::PdfImport { dialog, source } => match dialog.answer(id, action) {
                Some(answer) => {
                    crate::ui::dialog::close(root, dialog.layer);
                    if answer == DialogAnswer::Confirm {
                        self.start_pdf_preview(source);
                    }
                }
                None => self.popup = Some(Popup::PdfImport { dialog, source }),
            },
            Popup::RenameFailed { dialog, reveal } => self.on_rename_failed_popup(root, id, action, dialog, reveal),
            Popup::PdfNotice { dialog } => self.on_pdf_notice_popup(root, id, action, dialog),
            Popup::Delete { dialog, targets } => match dialog.answer(id, action) {
                Some(answer) => {
                    crate::ui::dialog::close(root, dialog.layer);
                    if answer == DialogAnswer::Confirm
                        && let Some(workspace) = self.tree.root().map(Path::to_path_buf)
                    {
                        file_ops::trash_all(&self.workspace.core, workspace, targets);
                        self.tree.clear_selection(root);
                    }
                }
                None => self.popup = Some(Popup::Delete { dialog, targets }),
            },
            other => self.popup = Some(other),
        }
    }

    fn on_study_popup_action(&mut self, root: &mut RenderRoot, id: WidgetId, action: &ErasedAction, popup: Popup) {
        match popup {
            Popup::StudyQuestion { layer, snapshot } => self.on_study_question(root, layer, snapshot, action),
            Popup::StudyAnswer { layer, snapshot, question } => self.on_study_answer(root, layer, snapshot, question, action),
            Popup::StudyPreview { dialog, copy } => self.on_study_preview(root, id, dialog, copy, action),
            Popup::StudyAddQuestion { layer, pending } => self.on_study_add_question(root, layer, pending, action),
            Popup::StudyAddAnswer { layer, pending, question } => self.on_study_add_answer(root, layer, pending, question, action),
            Popup::StudyAddCollection { layer, pending, choices } => self.on_study_add_collection(root, layer, pending, choices, action),
            Popup::StudyNewCollection { dialog, field, placeholder, pending, value } => self.on_study_new_collection(root, id, dialog, field, placeholder, pending, value, action),
            Popup::StudyManage { layer, revision, actions } => self.on_study_manage(root, layer, revision, actions, action),
            Popup::StudyRename { dialog, field, placeholder, collection_id, revision, value } => self.on_study_rename(root, id, dialog, field, placeholder, collection_id, revision, value, action),
            Popup::StudyDelete { dialog, collection_id, name, revision } => self.on_study_delete(root, id, dialog, collection_id, name, revision, action),
            Popup::StudyPicker { layer, choices, selected } => self.on_study_picker(root, layer, choices, selected, action),
            Popup::StudyCard { dialog, snapshot, index, revealed } => self.on_study_card(root, id, dialog, snapshot, index, revealed, action),
            Popup::StudyChoice { layer, snapshot, index, question, progress } => self.on_study_choice(root, layer, snapshot, index, question, progress, action),
            Popup::StudyChoiceResult { dialog, snapshot, index, progress } => self.on_study_choice_result(root, id, dialog, snapshot, index, progress, action),
            Popup::StudyMatchQuestion { layer, state } => self.on_study_match_question(root, layer, state, action),
            Popup::StudyMatchAnswer { layer, state, question_index } => self.on_study_match_answer(root, layer, state, question_index, action),
            Popup::StudyMatchFeedback { dialog, state } => self.on_study_match_feedback(root, id, dialog, state, action),
            Popup::StudyTypedEntry { dialog, field, placeholder, snapshot, index, progress, value } => self.on_study_typed(root, id, dialog, field, placeholder, snapshot, index, progress, value, action),
            Popup::StudyTypedResult { dialog, snapshot, index, progress } => self.on_study_typed_result(root, id, dialog, snapshot, index, progress, action),
            other => self.popup = Some(other),
        }
    }

    fn on_selector_popup_action(&mut self, root: &mut RenderRoot, id: WidgetId, action: &ErasedAction, popup: Popup) -> Outcome {
        match popup {
            Popup::SortMenu { layer, button } => match self.dropdown_answer(root, layer, button, id, action) {
                None => self.popup = Some(Popup::SortMenu { layer, button }),
                Some(chosen) => {
                    if let Some(sort) = chosen.and_then(|index| crate::ui::file_tree::Sort::ALL.get(index)) {
                        self.tree.set_sort(root, *sort);
                    }
                }
            },
            Popup::TabsMenu { layer, button } => match self.dropdown_answer(root, layer, button, id, action) {
                None => self.popup = Some(Popup::TabsMenu { layer, button }),
                Some(chosen) => return chosen.map_or_else(Outcome::default, |index| self.pick_tab(root, index)),
            },
            Popup::Viewer { layer } => {
                if action.downcast_ref::<crate::ui::viewer::ViewerClosed>().is_some() {
                    root.remove_layer(layer);
                } else {
                    self.popup = Some(Popup::Viewer { layer });
                }
            }
            other => self.popup = Some(other),
        }
        Outcome::default()
    }
}
