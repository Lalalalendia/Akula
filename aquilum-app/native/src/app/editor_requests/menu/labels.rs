use super::{EditorCommand, Entry, icons, t};

pub(super) fn resolve(commands: &[EditorCommand]) -> Vec<String> {
    commands
        .iter()
        .map(|command| {
            t(match command {
                EditorCommand::Copy => "common.copy",
                EditorCommand::Highlight => "editor.annotation.highlight",
                EditorCommand::Explain => "editor.annotation.explain",
                EditorCommand::ViewExplanation => "editor.annotation.viewExplanation",
                EditorCommand::ShowAnnotations => "editor.annotation.show",
                EditorCommand::HideAnnotations => "editor.annotation.hide",
                EditorCommand::CopyCode { .. } => "editor.copyCode",
                EditorCommand::VideoTranscript(_) => "settings.system.speech.transcript",
                EditorCommand::Paste => "common.paste",
                EditorCommand::InsertBook => "editor.insertBook",
                EditorCommand::InsertTable => "editor.insertTable",
                EditorCommand::InsertFrontmatter => "editor.insertFrontmatter",
                EditorCommand::RebindHeld => "editor.annotation.rebindHeld",
            })
        })
        .collect()
}

pub(super) fn entries<'a>(
    commands: &[EditorCommand],
    labels: &'a [String],
    has_selection: bool,
    has_frontmatter: bool,
) -> Vec<Entry<'a>> {
    commands
        .iter()
        .zip(labels)
        .map(|(command, label)| {
            let (icon, disabled) = match command {
                EditorCommand::Copy => (icons::COPY, !has_selection),
                EditorCommand::Highlight => (icons::TAG, false),
                EditorCommand::Explain => (icons::TAG, false),
                EditorCommand::ViewExplanation => (icons::TAG, false),
                EditorCommand::ShowAnnotations | EditorCommand::HideAnnotations => {
                    (icons::TAG, false)
                }
                EditorCommand::CopyCode { .. } => (icons::COPY, false),
                EditorCommand::VideoTranscript(_) => (icons::FILE_TEXT, false),
                EditorCommand::Paste => (icons::CLIPBOARD, false),
                EditorCommand::InsertBook => (icons::BOOK_OPEN, false),
                EditorCommand::InsertTable => (icons::TABLE, false),
                EditorCommand::InsertFrontmatter => (icons::TAG, has_frontmatter),
                EditorCommand::RebindHeld => (icons::TAG, false),
            };
            Entry {
                label,
                icon: Some(icon),
                disabled,
            }
        })
        .collect()
}
