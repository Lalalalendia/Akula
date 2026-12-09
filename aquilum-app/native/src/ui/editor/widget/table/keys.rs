use masonry::core::keyboard::KeyboardEvent;

use super::*;
use crate::ui::keymap::{self, Command, Scope};

impl TextEditor {
    pub(in super::super) fn table_key(&mut self, ctx: &mut EventCtx<'_>, event: &KeyboardEvent) -> bool {
        if !self.table_active() || event.state != KeyState::Down {
            return self.table_active();
        }
        if self.table.as_ref().is_some_and(|s| s.compose.is_some()) {
            ctx.set_handled();
            return true;
        }
        let command = keymap::command(&[Scope::Text, Scope::Navigation, Scope::Table], &event.key, event.modifiers);
        let editing = self.table.as_ref().is_some_and(|s| s.active.is_some());
        if matches!(command, Some(Command::Undo | Command::Redo)) {
            self.leave_table();
            self.sync_editing();
            return false;
        }
        let Some((session, view)) = self.table_parts() else {
            self.table = None;
            return false;
        };
        let mut clipboard = None;
        let outcome = if command == Some(Command::SelectAll) {
            session.select_all(view);
            Outcome::Repaint
        } else if editing {
            cell_key(session, view, event, command, &mut clipboard)
        } else {
            range_key(session, view, &event.key, command, &mut clipboard)
        };
        if let Some(text) = clipboard {
            ctx.set_clipboard(text);
        }
        self.apply(ctx, outcome);
        ctx.set_handled();
        true
    }

}

fn range_key(session: &mut Session, view: &TableView, key: &Key, command: Option<Command>, clipboard: &mut Option<String>) -> Outcome {
    match (command, key) {
        (Some(Command::Copy), _) => {
            *clipboard = session.range_text(view);
            Outcome::None
        }
        (Some(Command::Cut), _) => {
            *clipboard = session.range_text(view);
            session.clear_range(view)
        }
        (_, Key::Named(NamedKey::Delete | NamedKey::Backspace)) => session.clear_range(view),
        (Some(Command::Close), _) => {
            session.range = None;
            Outcome::Repaint
        }
        (_, _) => Outcome::None,
    }
}

fn cell_key(session: &mut Session, view: &TableView, event: &KeyboardEvent, command: Option<Command>, clipboard: &mut Option<String>) -> Outcome {
    let shift = event.modifiers.shift();
    match (command, &event.key) {
        (Some(Command::Copy), _) => {
            *clipboard = session.selected(view);
            Outcome::None
        }
        (Some(Command::Cut), _) => {
            *clipboard = session.selected(view);
            if clipboard.is_some() { session.insert(view, "") } else { Outcome::None }
        }
        (Some(Command::NextCell | Command::PreviousCell), _) => session.next(view, command == Some(Command::PreviousCell)),
        (Some(Command::CellBelow), _) => session.down(view),
        (Some(Command::Close), _) => Outcome::Leave,
        (_, Key::Named(NamedKey::Backspace)) => session.delete(view, false, command == Some(Command::DeleteWord)),
        (_, Key::Named(NamedKey::Delete)) => session.delete(view, true, command == Some(Command::DeleteWordForward)),
        (_, Key::Named(NamedKey::ArrowLeft | NamedKey::ArrowRight)) => {
            session.step(view, matches!(event.key, Key::Named(NamedKey::ArrowRight)), matches!(command, Some(Command::WordLeft | Command::WordRight)), shift);
            Outcome::Repaint
        }
        (_, Key::Named(NamedKey::Home | NamedKey::ArrowUp)) => {
            session.edge(view, false, shift);
            Outcome::Repaint
        }
        (_, Key::Named(NamedKey::End | NamedKey::ArrowDown)) => {
            session.edge(view, true, shift);
            Outcome::Repaint
        }
        (None, Key::Character(text)) if keymap::typing(event.modifiers) => session.insert(view, text),
        (_, _) => Outcome::None,
    }
}
