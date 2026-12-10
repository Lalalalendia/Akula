use super::super::vault::Vault;
use super::workspace::{indexed_vault, requested_vault, workspace_vault};
use super::{offset, 
    content, content_or_empty, flag, limit, open_after_write, optional_content, optional_names, optional_text,
    require_write, shorten, text, write_retrying,
};
use crate::files::document::{snapshot_of, text_from_bytes};
use crate::files::error::FileCommandError;
use crate::files::gate;
use crate::history::Source;
use crate::search::headings::{self, Heading};
use crate::text::matcher::{Matcher, IGNORE_CASE};
use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use crate::app_core::Core;

mod schema;
mod listing;
use listing::{list_notes, list_folders};

const READ_LIMIT: usize = 8_000;
const MANY_READ_LIMIT: usize = 2_000;
const LIST_LIMIT: usize = 200;
const BATCH_LIMIT: usize = 100;

pub fn definitions() -> Vec<Value> {
    schema::definitions()
}

pub fn call(
    core: &Core,
    name: &str,
    arguments: &Value,
) -> Option<Result<Value, String>> {
    Some(match name {
        "read_note" => read_note(core, arguments),
        "create_note" => create_note(core, arguments),
        "update_note" => update_note(core, arguments),
        "rename_note" => rename_note(core, arguments),
        "move_note" => move_note(core, arguments),
        "delete_note" => delete_note(core, arguments),
        "list_notes" => list_notes(core, arguments),
        "note_outline" => note_outline(core, arguments),
        "list_folders" => list_folders(core, arguments),
        _ => return None,
    })
}

fn read_note(core: &Core, arguments: &Value) -> Result<Value, String> {
    let vault = requested_vault(core, arguments)?;
    let Some(many) = optional_names(arguments, "notes")? else {
        let size = limit(arguments, READ_LIMIT, 40_000);
        return read_one(&vault, &text(arguments, "note")?, arguments, size);
    };
    if many.len() > BATCH_LIMIT {
        return Err(format!(
            "За один вызов читается не больше {BATCH_LIMIT} заметок, запрошено {}",
            many.len()
        ));
    }
    let size = limit(arguments, MANY_READ_LIMIT, 40_000);
    let notes = many
        .iter()
        .map(|name| match read_one(&vault, name, arguments, size) {
            Ok(note) => note,
            Err(error) => json!({ "note": name, "error": error }),
        })
        .collect::<Vec<_>>();
    Ok(json!({ "notes": notes }))
}

fn read_one(vault: &Vault, name: &str, arguments: &Value, size: usize) -> Result<Value, String> {
    let note = vault.note(name)?;
    let bytes = vault.read_note_bytes(&note)?; let (content, revision) = if flag(arguments, "includeRevision", false) {
        let snapshot = snapshot_of(bytes).map_err(|error| error.to_string())?;
        (snapshot.content, Some(snapshot.hash))
    } else {
        (text_from_bytes(bytes).map_err(|error| error.to_string())?, None)
    };
    let meta = super::frontmatter::map(&content);
    let (content, section) = match optional_text(arguments, "heading").as_deref() {
        Some(wanted) => {
            let outline = headings::headings(&content);
            let heading = single_heading(&outline, wanted)?;
            (
                content[heading.start..heading.content.end].to_owned(),
                Some(heading.title.clone()),
            )
        }
        None => (content, None),
    };

    let offset = offset(arguments);
    let (body, total) = window(&content, offset, size)?;
    let shown = size.min(total.saturating_sub(offset));
    let end = offset.saturating_add(shown);

    let mut result = json!({
        "path": vault.relative(&note),
        "frontmatter": meta,
        "heading": section,
        "content": body,
        "totalChars": total,
        "truncated": end < total,
        "nextOffset": (end < total).then_some(end),
    });
    if let Some(revision) = revision {
        result["revision"] = json!(revision);
    }
    Ok(result)
}

pub fn window(text: &str, offset: usize, size: usize) -> Result<(&str, usize), String> {
    let stop = offset.saturating_add(size);
    let mut start = (offset == 0).then_some(0);
    let mut end = None;
    let mut total = 0;
    for (index, (byte, _)) in text.char_indices().enumerate() {
        total = index + 1;
        if index == offset {
            start = Some(byte);
        }
        if index == stop {
            end = Some(byte);
        }
    }
    let start = start
        .or_else(|| (offset == total).then_some(text.len()))
        .ok_or_else(|| format!("Смещение {offset} за концом текста: всего символов {total}"))?;
    Ok((&text[start..end.unwrap_or(text.len())], total))
}

fn note_outline(core: &Core, arguments: &Value) -> Result<Value, String> {
    let vault = requested_vault(core, arguments)?;
    let note = vault.note_argument(arguments)?;
    let content = text_from_bytes(vault.read_note_bytes(&note)?).map_err(|error| error.to_string())?;
    let items = headings::headings(&content)
        .iter()
        .map(|heading| {
            json!({
                "level": heading.level,
                "heading": heading.title,
                "chars": content[heading.content.clone()].chars().count(),
            })
        })
        .collect::<Vec<_>>();
    Ok(json!({
        "note": vault.relative(&note),
        "totalChars": content.chars().count(),
        "outline": items,
    }))
}

fn single_heading<'a>(outline: &'a [Heading], wanted: &str) -> Result<&'a Heading, String> {
    let found = headings::matching(outline, wanted);
    match found.len() {
        0 => Err(format!("Заголовок не найден: {wanted}")),
        1 => Ok(found[0]),
        count => Err(format!(
            "Заголовок «{wanted}» встречается в заметке больше одного раза (всего: {count}) — правьте через findReplace или переименуйте один из разделов"
        )),
    }
}

fn create_note(core: &Core, arguments: &Value) -> Result<Value, String> {
    require_write(core)?;
    let vault = requested_vault(core, arguments)?;
    let requested = requested_notes(arguments)?;
    let batch = requested.len() > 1;
    let version_name = optional_text(arguments, "versionName");

    let mut created = Vec::new();
    let mut failed = Vec::new();
    let mut paths = Vec::new();
    for (path, initial) in &requested {
        match create_one(core, &vault, path, initial, version_name.as_deref()) {
            Ok(path) => {
                created.push(vault.relative(&path));
                paths.push(path);
            }
            Err(error) => failed.push(json!({ "path": path, "error": error })),
        }
    }

    if vault.visible && flag(arguments, "open", !batch) {
        if let Some(last) = paths.last() {
            super::super::bridge::open_note_after_write(core, last);
        }
    }

    if !batch {
        let path = created.into_iter().next().ok_or_else(|| {
            failed
                .first()
                .and_then(|entry| entry["error"].as_str())
                .unwrap_or("Заметка не создана")
                .to_owned()
        })?;
        return Ok(json!({
            "path": path,
            "workspace": vault.root.to_string_lossy(),
            "created": true,
        }));
    }
    Ok(json!({
        "workspace": vault.root.to_string_lossy(),
        "created": created,
        "failed": failed,
    }))
}

fn create_one(
    core: &Core,
    vault: &Vault,
    requested: &str,
    initial: &str,
    version_name: Option<&str>,
) -> Result<PathBuf, String> {
    let path = vault.note_path(requested)?;
    if path.exists() {
        return Err(format!("Заметка уже существует: {}", vault.relative(&path)));
    }
    if let Some(parent) = path.parent() {
        gate::ensure_folder_tree(core, parent).map_err(|error| error.to_string())?;
    }
    gate::create(core, &path, initial, Source::Agent, version_name).map_err(|error| error.to_string())?;
    Ok(path)
}

fn requested_notes(arguments: &Value) -> Result<Vec<(String, String)>, String> {
    let Some(list) = arguments.get("notes") else {
        return Ok(vec![(
            text(arguments, "path")?,
            optional_content(arguments, "content").unwrap_or_default(),
        )]);
    };
    let list = list
        .as_array()
        .ok_or_else(|| "Аргумент «notes» — список объектов вида {path, content}".to_owned())?;
    if list.is_empty() {
        return Err("Список «notes» пуст: нечего создавать".to_owned());
    }
    if list.len() > BATCH_LIMIT {
        return Err(format!(
            "За один вызов создаётся не больше {BATCH_LIMIT} заметок, запрошено {}",
            list.len()
        ));
    }
    list.iter()
        .map(|item| {
            let path = item
                .get("path")
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|value| !value.is_empty())
                .ok_or_else(|| "У каждой заметки в «notes» должен быть непустой path".to_owned())?;
            let initial = item
                .get("content")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_owned();
            Ok((path.to_owned(), initial))
        })
        .collect()
}

fn update_note(core: &Core, arguments: &Value) -> Result<Value, String> {
    require_write(core)?;
    let vault = requested_vault(core, arguments)?;
    let note = vault.note_argument(arguments)?;
    let edit = edit_from(arguments)?;
    let version_name = optional_text(arguments, "versionName");
    let expected = expected_revision(arguments)?;
    let (changed, next, revision) = match expected.as_deref() {
        Some(expected) => {
            let (changed, next, revision) = write_with_expected_revision(
                core, &vault, &note, &edit, expected, version_name.as_deref()
            )?;
            (changed, next, Some(revision))
        }
        None => {
            let (changed, next) = write_retrying(
                core, &vault, &note, Source::Agent, version_name.as_deref(),
                |current| compose(current, &edit),
            )?;
            (changed, next, None)
        }
    };
    if !changed && revision.is_none() {
        return Ok(json!({ "path": vault.relative(&note), "changed": false }));
    }
    if changed {
        open_after_write(core, &vault, &note, arguments);
    }
    let mut result = json!({
        "path": vault.relative(&note),
        "changed": changed,
        "chars": next.chars().count(),
    });
    if let Some(revision) = revision {
        result["revision"] = json!(revision);
    }
    Ok(result)
}

fn expected_revision(arguments: &Value) -> Result<Option<String>, String> {
    if arguments.get("expectedRevision").is_none() {
        return Ok(None);
    }
    let value = text(arguments, "expectedRevision")?;
    if value.len() != 64
        || !value.bytes().all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
    {
        return Err("expectedRevision должен быть 64-символьным BLAKE3 в нижнем регистре".to_owned());
    }
    Ok(Some(value))
}

fn revision_conflict(vault: &Vault, note: &Path, expected: &str, actual: Option<&str>) -> String {
    json!({
        "code": "MCP_REVISION_CONFLICT",
        "path": vault.relative(note),
        "expectedRevision": expected,
        "actualRevision": actual,
        "retryable": false,
        "message": "Заметка изменилась; перечитайте её и заново подготовьте правку",
    })
    .to_string()
}

fn write_with_expected_revision(
    core: &Core,
    vault: &Vault,
    note: &Path,
    edit: &Edit,
    expected: &str,
    version_name: Option<&str>,
) -> Result<(bool, String, String), String> {
    let snapshot = snapshot_of(vault.read_note_bytes(note)?).map_err(|error| error.to_string())?;
    if snapshot.hash != expected {
        return Err(revision_conflict(vault, note, expected, Some(&snapshot.hash)));
    }
    let content = compose(&snapshot.content, edit)?;
    if content == snapshot.content {
        return Ok((false, content, snapshot.hash));
    }
    match gate::write(core, note, &content, Some(expected), Source::Agent, version_name) {
        Ok(published) => Ok((true, content, published.hash)),
        Err(FileCommandError::Conflict { .. }) => {
            let actual = vault.read_note_bytes(note).ok().and_then(|bytes| snapshot_of(bytes).ok()).map(|latest| latest.hash);
            Err(revision_conflict(vault, note, expected, actual.as_deref()))
        }
        Err(error) => Err(error.to_string()),
    }
}

struct Edit {
    mode: String,
    content: String,
    find: Option<String>,
    heading: Option<String>,
    all: bool,
}

fn edit_from(arguments: &Value) -> Result<Edit, String> {
    let mode = optional_text(arguments, "mode").unwrap_or_else(|| "append".to_owned());
    let content = match mode.as_str() {
        "findReplace" | "replaceSection" => content_or_empty(arguments, "content")?,
        _ => content(arguments, "content")?,
    };
    Ok(Edit {
        mode,
        content,
        find: optional_content(arguments, "find"),
        heading: optional_text(arguments, "heading"),
        all: flag(arguments, "all", false),
    })
}

impl Edit {
    fn heading(&self) -> Result<&str, String> {
        self.heading
            .as_deref()
            .ok_or_else(|| format!("Для режима {} нужен аргумент «heading»", self.mode))
    }
}

fn compose(current: &str, edit: &Edit) -> Result<String, String> {
    let content = edit.content.as_str();
    match edit.mode.as_str() {
        "replace" => Ok(content.to_owned()),
        "append" => Ok(join_blocks(current, content)),
        "prepend" => Ok(join_blocks(content, current)),
        "findReplace" => {
            let needle = edit
                .find
                .as_deref()
                .ok_or("Для режима findReplace нужен аргумент «find»")?;
            match current.matches(needle).count() {
                0 => Err(format!("Текст не найден в заметке: {}", shorten(needle, 80))),
                count if count > 1 && !edit.all => Err(format!(
                    "Текст встречается в заметке больше одного раза (всего: {count}) — уточните «find» или передайте all: true"
                )),
                _ => Ok(current.replace(needle, content)),
            }
        }
        "underHeading" => write_section(current, edit.heading()?, content, false),
        "replaceSection" => write_section(current, edit.heading()?, content, true),
        other => Err(format!("Неизвестный режим правки: {other}")),
    }
}

fn join_blocks(before: &str, after: &str) -> String {
    if before.trim().is_empty() {
        return after.to_owned();
    }
    format!("{}\n\n{}", before.trim_end_matches('\n'), after.trim_start_matches('\n'))
}

fn write_section(
    current: &str,
    heading: &str,
    content: &str,
    replace: bool,
) -> Result<String, String> {
    let outline = headings::headings(current);
    let section = single_heading(&outline, heading)?.content.clone();
    let kept = if replace { section.end } else { section.start };
    let tail = current[kept..].trim_start_matches('\n');

    let mut next = String::with_capacity(current.len() + content.len() + 3);
    next.push_str(&current[..section.start]);
    let body = content.trim_matches('\n');
    if !body.is_empty() {
        next.push('\n');
        next.push_str(body);
        next.push('\n');
    }
    if !tail.is_empty() {
        next.push('\n');
        next.push_str(tail);
    }
    Ok(next)
}

fn rename_note(core: &Core, arguments: &Value) -> Result<Value, String> {
    require_write(core)?;
    let vault = indexed_vault(core, arguments)?;
    let note = vault.note_argument(arguments)?;
    let title = text(arguments, "title")?;
    if title.contains(['/', '\\']) {
        return Err("Название не должно содержать разделители пути — используйте move_note".to_owned());
    }
    let target = note.with_file_name(format!("{}.md", title.trim_end_matches(".md")));
    if target == note {
        return Ok(json!({ "path": vault.relative(&note), "renamed": false }));
    }
    if target.exists() {
        return Err(format!("Заметка уже существует: {}", vault.relative(&target)));
    }

    let result = gate::rename(core, &note, &target).map_err(|error| error.to_string())?;
    Ok(json!({
        "path": vault.relative(&target),
        "renamed": true,
        "updatedLinks": result.updated_paths.len(),
    }))
}

fn move_note(core: &Core, arguments: &Value) -> Result<Value, String> {
    require_write(core)?;
    let vault = indexed_vault(core, arguments)?;
    let note = vault.note_argument(arguments)?;
    let file_name = note
        .file_name()
        .ok_or("Не удалось определить имя файла")?
        .to_owned();
    let folder = optional_text(arguments, "folder").unwrap_or_default();

    let destination = match optional_text(arguments, "toWorkspace") {
        Some(input) => workspace_vault(core, &input)?,
        None => vault.clone(),
    };
    let target = destination.folder(&folder)?.join(&file_name);
    if destination.root == vault.root {
        return move_inside_vault(core, &vault, &note, target);
    }
    if target.exists() {
        return Err(format!("В целевой базе уже есть {}", destination.relative(&target)));
    }
    if let Some(parent) = target.parent() {
        gate::ensure_folder_tree(core, parent).map_err(|error| error.to_string())?;
    }

    let broken = core
        .search
        .backlinks(&vault.root.to_string_lossy(), &note.to_string_lossy())
        .map(|links| {
            links
                .iter()
                .map(|link| vault.relative(Path::new(&link.path)))
                .collect::<Vec<_>>()
        })
        .unwrap_or_default();

    gate::move_across(core, &note, &target).map_err(|error| error.to_string())?;
    Ok(json!({
        "path": destination.relative(&target),
        "workspace": destination.root.to_string_lossy(),
        "brokenLinks": broken,
    }))
}

fn move_inside_vault(
    core: &Core,
    vault: &Vault,
    note: &Path,
    target: PathBuf,
) -> Result<Value, String> {
    if target == note {
        return Ok(json!({ "path": vault.relative(note), "moved": false }));
    }
    if target.exists() {
        return Err(format!("Заметка уже существует: {}", vault.relative(&target)));
    }
    if let Some(parent) = target.parent() {
        gate::ensure_folder_tree(core, parent).map_err(|error| error.to_string())?;
    }
    let result = gate::rename(core, note, &target).map_err(|error| error.to_string())?;
    Ok(json!({
        "path": vault.relative(&target),
        "moved": true,
        "updatedLinks": result.updated_paths.len(),
    }))
}

fn delete_note(core: &Core, arguments: &Value) -> Result<Value, String> {
    require_write(core)?;
    let vault = requested_vault(core, arguments)?;
    let note = vault.note_argument(arguments)?;
    let target = gate::trash(core, &vault.root, &note).map_err(|error| error.to_string())?;
    Ok(json!({
        "deleted": vault.relative(&note),
        "trash": vault.relative(&target),
    }))
}


#[cfg(test)]
mod tests {
    include!("notes/notes_tests.rs");
}

#[cfg(test)]
mod revision_tests {
    include!("notes/revision_tests.rs");
}
