mod labels;
use masonry::app::RenderRoot;
use masonry::core::{ErasedAction, WidgetId};
use masonry::kurbo::Point;

use super::super::{App, Popup};
use crate::frontmatter;
use crate::i18n::t;
use crate::ui::editor::{TableCommand, TextEditor};
use crate::ui::icons;
use crate::ui::menu::{Entry, Menu, MenuChoice};

#[derive(Clone, Debug, PartialEq)]
pub enum EditorCommand {
    Copy, Highlight, Explain, ViewExplanation, ShowAnnotations, HideAnnotations,
    CopyCode { editor: WidgetId, opener: usize },
    VideoTranscript(std::path::PathBuf),
    Paste,
    InsertBook,
    InsertTable,
    InsertFrontmatter, RebindHeld,
}

impl App {
    pub(in crate::app) fn open_table_menu(&mut self, root: &mut RenderRoot, at: Point, commands: Vec<(TableCommand, bool)>) {
        let mut labels: Vec<String> = commands.iter().map(|(c, _)| t(c.label_key())).collect(); labels.push(t("editor.table.studyPreview")); labels.push(t("editor.table.studyAdd"));
        let mut entries: Vec<Entry<'_>> = commands.iter().zip(&labels).map(|((c, enabled), label)| Entry { label, icon: Some(c.icon()), disabled: !enabled }).collect(); entries.push(Entry { label: &labels[labels.len() - 2], icon: Some(icons::BOOK_OPEN), disabled: false }); entries.push(Entry { label: labels.last().expect("study add label"), icon: Some(icons::TABLE), disabled: false });
        let menu = Menu::entries(&t("editor.table.menuAria"), &entries);
        let commands: Vec<TableCommand> = commands.into_iter().map(|(c, _)| c).collect();
        let layer = menu.id();
        root.add_layer(menu, Menu::context_origin(at, entries.len(), self.window));
        root.focus_on(Some(layer));
        self.popup = Some(Popup::TableMenu { layer, commands });
    }

    pub(in crate::app) fn on_table_menu(&mut self, root: &mut RenderRoot, layer: WidgetId, commands: Vec<TableCommand>, action: &ErasedAction) {
        let Some(choice) = action.downcast_ref::<MenuChoice>() else {
            self.popup = Some(Popup::TableMenu { layer, commands });
            return;
        };
        let MenuChoice::Item(item) = choice else { return };
        root.remove_layer(layer);
        if *item == commands.len() { self.open_study_from_active_table(root); return; } if *item == commands.len() + 1 { self.open_study_add(root); return; }
        let Some(&command) = commands.get(*item) else { return };
        if let Some(ids) = &self.note_ids {
            let body = ids.body.id();
            root.focus_on(Some(body));
            ids.body.edit(root, |mut editor| TextEditor::table_command(&mut editor, command));
        }
    }
    pub(in crate::app) fn open_editor_context_menu(&mut self, root: &mut RenderRoot, at: Point, has_selection: bool, code: Option<(WidgetId, usize)>) {
        let has_frontmatter = frontmatter::end_of(&self.text).is_some();
        let mut commands = vec![EditorCommand::Copy]; if has_selection { commands.push(EditorCommand::Highlight); commands.push(EditorCommand::Explain); commands.push(EditorCommand::ViewExplanation); } commands.extend([EditorCommand::ShowAnnotations, EditorCommand::HideAnnotations]);
        if let Some((editor, opener)) = code {
            commands.push(EditorCommand::CopyCode { editor, opener });
        }
        commands.extend([
            EditorCommand::Paste,
            EditorCommand::InsertBook,
            EditorCommand::InsertTable,
            EditorCommand::InsertFrontmatter,
        ]); if has_selection { commands.push(EditorCommand::RebindHeld); }
        self.mount_editor_menu(root, at, commands, has_selection, has_frontmatter);
    }

    pub(super) fn mount_editor_menu(&mut self, root: &mut RenderRoot, at: Point, commands: Vec<EditorCommand>, has_selection: bool, has_frontmatter: bool) {
        let labels = labels::resolve(&commands);
        let entries = labels::entries(&commands, &labels, has_selection, has_frontmatter);
        let menu = Menu::entries(&t("editor.actions"), &entries);
        let layer = menu.id();
        root.add_layer(menu, Menu::context_origin(at, entries.len(), self.window));
        root.focus_on(Some(layer));
        self.popup = Some(Popup::EditorMenu { layer, commands });
    }

    pub(in crate::app) fn on_editor_menu(&mut self, root: &mut RenderRoot, layer: WidgetId, commands: Vec<EditorCommand>, action: &ErasedAction) {
        let Some(choice) = action.downcast_ref::<MenuChoice>() else {
            self.popup = Some(Popup::EditorMenu { layer, commands });
            return;
        };
        let MenuChoice::Item(item) = choice else { return };
        root.remove_layer(layer);
        let Some(command) = commands.get(*item) else { return };
        let Some(ids) = &self.note_ids else { return };
        let body = ids.body;
        root.focus_on(Some(body.id()));
        match command { EditorCommand::Highlight => self.open_annotation_colors(root), EditorCommand::Explain => self.open_annotation_explanation(root), EditorCommand::ViewExplanation => self.preview_annotation_explanation(root), EditorCommand::ShowAnnotations => self.refresh_annotation_overlay(root), EditorCommand::HideAnnotations => self.hide_annotation_overlay(root), EditorCommand::RebindHeld => self.rebind_selected_annotation(root),
            EditorCommand::Copy => copy_menu_selection(root, body),
            EditorCommand::CopyCode { editor, opener } => copy_menu_code(root, body, *editor, *opener),
            EditorCommand::VideoTranscript(source) => self.open_video_transcript(root, source.clone()),
            EditorCommand::Paste => {
                if let Ok(mut cb) = arboard::Clipboard::new()
                    && let Ok(text) = cb.get_text()
                {
                    body.edit(root, |mut e| TextEditor::insert_text(&mut e, &text));
                }
            }
            EditorCommand::InsertBook => {
                body.edit(root, |mut e| TextEditor::insert_text(&mut e, "> [!book] [[Название книги]]\n"));
            }
            EditorCommand::InsertTable => {
                body.edit(root, |mut e| TextEditor::insert_table(&mut e, 2, 2));
            }
            EditorCommand::InsertFrontmatter => {
                if frontmatter::end_of(&self.text).is_none() {
                    let mut text = self.text.clone();
                    text.insert(0, frontmatter::template(&[(frontmatter::TAGS, "[]")]));
                    self.commit_text(root, text);
                }
            }
        }
    }
}

fn copy_menu_selection(root: &RenderRoot, body: crate::ui::handle::Handle<TextEditor>) {
        let selected = body.get(root).and_then(|e| e.inner().selected_text());
        if let Some(text) = selected
            && let Ok(mut cb) = arboard::Clipboard::new()
        {
            let _ = cb.set_text(text);
        }
}

fn copy_menu_code(root: &RenderRoot, body: crate::ui::handle::Handle<TextEditor>, editor: WidgetId, opener: usize) {
        // Resolve lazily against the exact editor that opened this menu.
        // Large code bodies are allocated only after the user chooses Copy.
        let source = if body.id() == editor {
            body.get(root).and_then(|widget| widget.inner().fenced_code_body_from_start(opener))
        } else {
            None
        };
        if let Some(source) = source
            && let Ok(mut cb) = arboard::Clipboard::new()
        {
            let _ = cb.set_text(source);
        }
}
