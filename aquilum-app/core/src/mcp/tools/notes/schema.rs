//! Public note-tool descriptors, in their original wire order.
use super::super::{tool, version_name_property, workspace_property};
use serde_json::{json, Value};

pub(super) fn definitions() -> Vec<Value> {
    vec![
        read_note_definition(),
        create_note_definition(),
        update_note_definition(),
        rename_note_definition(),
        move_note_definition(),
        delete_note_definition(),
        list_notes_definition(),
        note_outline_definition(),
        list_folders_definition(),
    ]
}

fn read_note_definition() -> Value {
        tool(
            "read_note",
            "Прочитать заметку целиком или один её раздел (аргумент heading). Несколько заметок за раз читаются через notes — ответ придёт списком, и по умолчанию каждая обрезается до 2000 символов. Поля frontmatter возвращаются отдельным объектом frontmatter, значения-списки в нём приходят массивом, менять их надо через set_frontmatter. Длинный текст отдаётся частями: смотрите поля truncated и nextOffset.",
            json!({
                "note": { "type": "string", "description": "Путь или название заметки" },
                "notes": { "type": "array", "items": { "type": "string" }, "description": "Несколько заметок за один вызов, не больше 100; вместо note" },
                "heading": { "type": "string", "description": "Читать только этот раздел: заголовок и текст до следующего заголовка того же или более высокого уровня" },
                "offset": { "type": "integer", "description": "С какого символа читать" },
                "limit": { "type": "integer", "description": "Сколько символов вернуть, по умолчанию 8000" },
                "includeRevision": { "type": "boolean", "description": "Вернуть BLAKE3-хэш исходных байтов всей заметки (revision) для условной записи; по умолчанию нет" },
                "workspace": workspace_property(),
            }),
            &["note"],
        )
}

fn create_note_definition() -> Value {
        tool(
            "create_note",
            "Создать заметку. Папки создаются автоматически. Если файл по этому пути уже есть, вызов вернёт ошибку и ничего не изменит, поэтому проверять существование заранее не нужно. Для импорта передайте notes — список заметок создаётся за один вызов, ошибка на одной не отменяет остальные, а вкладки при этом не открываются.",
            json!({
                "path": { "type": "string", "description": "Путь от корня базы, например «Проекты/Идея.md»" },
                "content": { "type": "string", "description": "Начальное содержимое" },
                "notes": { "type": "array", "items": { "type": "object" }, "description": "Пачка заметок: список объектов {path, content}, не больше 100; вместо path и content" },
                "workspace": workspace_property(),
                "open": { "type": "boolean", "description": "Открыть заметку вкладкой в приложении: по умолчанию да для одной заметки и нет для пачки" },
                "versionName": version_name_property(),
            }),
            &[],
        )
}

fn update_note_definition() -> Value {
        tool(
            "update_note",
            "Изменить текст заметки. Правьте разделом (underHeading, replaceSection) или точной заменой (findReplace); mode=replace перезаписывает всю заметку целиком вместе с frontmatter, поэтому метаданные меняйте через set_frontmatter, а не режимом replace.",
            json!({
                "note": { "type": "string", "description": "Путь или название заметки" },
                "mode": {
                    "type": "string",
                    "enum": ["append", "prepend", "replace", "findReplace", "underHeading", "replaceSection"],
                    "description": "Способ правки, по умолчанию append. underHeading вставляет текст первым абзацем раздела, replaceSection заменяет текст раздела, сохраняя заголовок",
                },
                "content": { "type": "string", "description": "Новый текст или замена; в режимах findReplace и replaceSection может быть пустым — тогда найденный текст или текст раздела удаляется" },
                "find": { "type": "string", "description": "Что заменить в режиме findReplace" },
                "heading": { "type": "string", "description": "Заголовок раздела для режимов underHeading и replaceSection" },
                "all": { "type": "boolean", "description": "В режиме findReplace заменить все вхождения; по умолчанию нет, и на нескольких вхождениях вернётся ошибка с их числом" },
                "open": { "type": "boolean", "description": "Открыть заметку вкладкой в приложении, по умолчанию да; в другой базе вкладка не открывается" },
                "versionName": version_name_property(),
                "expectedRevision": { "type": "string", "description": "Необязательный BLAKE3 revision из read_note includeRevision=true; если файл изменён, запись отвергается без повтора" },
                "workspace": workspace_property(),
            }),
            &["note", "content"],
        )
}

fn rename_note_definition() -> Value {
        tool(
            "rename_note",
            "Переименовать заметку с обновлением всех входящих ссылок [[...]].",
            json!({
                "note": { "type": "string", "description": "Путь или название заметки" },
                "title": { "type": "string", "description": "Новое название без расширения" },
                "workspace": workspace_property(),
            }),
            &["note", "title"],
        )
}

fn move_note_definition() -> Value {
        tool(
            "move_note",
            "Переместить заметку в другую папку или в другую базу знаний.",
            json!({
                "note": { "type": "string", "description": "Путь или название заметки" },
                "folder": { "type": "string", "description": "Папка назначения, пусто — корень базы" },
                "workspace": workspace_property(),
                "toWorkspace": { "type": "string", "description": "База назначения для переноса между базами: путь или имя из list_workspaces" },
            }),
            &["note"],
        )
}

fn delete_note_definition() -> Value {
        tool(
            "delete_note",
            "Удалить заметку: файл переносится в корзину базы на то же место внутри .trash и хранится там по сроку из настроек. Вернуть можно через restore_note, посмотреть — через list_trash.",
            json!({
                "note": { "type": "string", "description": "Путь или название заметки" },
                "workspace": workspace_property(),
            }),
            &["note"],
        )
}

fn list_notes_definition() -> Value {
        tool(
            "list_notes",
            "Все заметки базы знаний постранично: total — сколько всего, nextOffset — с чего продолжить. Дешёвый способ увидеть базу целиком. С sort=links заметки идут объектами {path, links} от самых цитируемых: это карта хабов незнакомой базы.",
            json!({
                "folder": { "type": "string", "description": "Папка, пусто — вся база" },
                "query": { "type": "string", "description": "Подстрока в названии" },
                "offset": { "type": "integer", "description": "Сколько путей пропустить, чтобы получить следующую страницу" },
                "limit": { "type": "integer", "description": "Сколько путей вернуть, по умолчанию 100, максимум 200" },
                "sort": { "type": "string", "enum": ["path", "links"], "description": "path — по пути (по умолчанию), links — по числу заметок, которые ссылаются на эту" },
                "workspace": workspace_property(),
            }),
            &[],
        )
}

fn note_outline_definition() -> Value {
        tool(
            "note_outline",
            "Заголовки заметки с уровнем и размером раздела. Нужный раздел дальше читается через read_note с аргументом heading.",
            json!({
                "note": { "type": "string", "description": "Путь или название заметки" },
                "workspace": workspace_property(),
            }),
            &["note"],
        )
}

fn list_folders_definition() -> Value {
        tool(
            "list_folders",
            "Структура папок базы знаний.",
            json!({ "workspace": workspace_property() }),
            &[],
        )
}
