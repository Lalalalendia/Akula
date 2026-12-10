    use super::{compose, edit_from, Edit};
    use serde_json::json;

    const NOTE: &str = "# Заголовок\n\nПервый абзац.\n";
    const SECTIONS: &str = "# Один\n\nтекст\n\n## Два\n\nещё\n\n### Три\n\nглубже\n";

    fn edit(mode: &str, content: &str) -> Edit {
        Edit {
            mode: mode.to_owned(),
            content: content.to_owned(),
            find: None,
            heading: None,
            all: false,
        }
    }

    fn under(mode: &str, heading: &str, content: &str) -> Edit {
        Edit {
            heading: Some(heading.to_owned()),
            ..edit(mode, content)
        }
    }

    fn replacing(find: &str, content: &str, all: bool) -> Edit {
        Edit {
            find: Some(find.to_owned()),
            all,
            ..edit("findReplace", content)
        }
    }

    #[test]
    fn appends_and_prepends_with_a_blank_line() {
        assert_eq!(
            compose(NOTE, &edit("append", "Новый абзац.")).unwrap(),
            "# Заголовок\n\nПервый абзац.\n\nНовый абзац."
        );
        assert_eq!(
            compose(NOTE, &edit("prepend", "Сверху.")).unwrap(),
            "Сверху.\n\n# Заголовок\n\nПервый абзац.\n"
        );
    }

    #[test]
    fn appends_to_an_empty_note_without_leading_blank_lines() {
        assert_eq!(compose("", &edit("append", "Первый текст")).unwrap(), "Первый текст");
    }

    #[test]
    fn reports_missing_find_target_instead_of_silently_doing_nothing() {
        assert!(compose(NOTE, &replacing("нет такого", "Замена", false)).is_err());
        assert_eq!(
            compose(NOTE, &replacing("Первый", "Второй", false)).unwrap(),
            "# Заголовок\n\nВторой абзац.\n"
        );
    }

    #[test]
    fn refuses_to_replace_several_occurrences_unless_asked() {
        let note = "маркер и ещё маркер\n";
        let error = compose(note, &replacing("маркер", "замена", false)).unwrap_err();
        assert!(error.contains("2"), "в ошибке названо число вхождений: {error}");
        assert_eq!(
            compose(note, &replacing("маркер", "замена", true)).unwrap(),
            "замена и ещё замена\n"
        );
    }

    #[test]
    fn inserts_under_the_requested_heading_and_keeps_the_rest() {
        let updated = compose(SECTIONS, &under("underHeading", "## Два", "вставка")).unwrap();
        assert!(updated.contains("## Два\n\nвставка\n\nещё"));
        assert!(updated.contains("### Три\n\nглубже"));
        assert!(updated.ends_with('\n'), "финальный перевод строки не теряется");
        assert!(compose(SECTIONS, &under("underHeading", "Нет такого", "вставка")).is_err());
    }

    #[test]
    fn replaces_a_section_without_touching_its_neighbours() {
        let updated = compose(SECTIONS, &under("replaceSection", "### Три", "новое")).unwrap();
        assert!(updated.contains("### Три\n\nновое"));
        assert!(!updated.contains("глубже"));
        assert!(updated.contains("## Два\n\nещё"));
        assert!(updated.ends_with('\n'));
    }

    #[test]
    fn replacing_a_section_stops_at_the_next_heading_of_the_same_level() {
        let updated = compose(SECTIONS, &under("replaceSection", "## Два", "новое")).unwrap();
        assert!(updated.contains("## Два\n\nновое"));
        assert!(!updated.contains("глубже"), "вложенный раздел входит в заменяемый");
        assert!(updated.starts_with("# Один\n\nтекст\n"));
    }

    #[test]
    fn refuses_an_ambiguous_heading() {
        let note = "## Два\n\nпервый\n\n## Два\n\nвторой\n";
        let error = compose(note, &under("replaceSection", "Два", "новое")).unwrap_err();
        assert!(error.contains("2"), "в ошибке названо число заголовков: {error}");
    }

    #[test]
    fn an_empty_replacement_deletes_the_text_or_empties_the_section() {
        let deleting = edit_from(&json!({ "mode": "findReplace", "find": " абзац", "content": "" })).unwrap();
        assert_eq!(compose(NOTE, &deleting).unwrap(), "# Заголовок\n\nПервый.\n");
        let emptying = edit_from(&json!({ "mode": "replaceSection", "heading": "## Два", "content": "" })).unwrap();
        assert_eq!(compose(SECTIONS, &emptying).unwrap(), "# Один\n\nтекст\n\n## Два\n");
        assert!(edit_from(&json!({ "mode": "replace", "content": "" })).is_err(), "пустой replace стёр бы заметку");
        assert!(edit_from(&json!({ "mode": "findReplace", "find": "x" })).is_err(), "content обязателен");
    }

    #[test]
    fn rejects_an_unknown_mode_and_a_section_edit_without_a_heading() {
        assert!(compose(NOTE, &edit("patch", "текст")).is_err());
        assert!(compose(NOTE, &edit("replaceSection", "текст")).is_err());
    }

    #[test]
    fn mcp_nested_create_and_move_do_not_make_folders_on_cold_core_hold() {
        use super::{create_one, move_inside_vault};
        use crate::app_core::{Core, CoreEvent};
        use crate::mcp::vault::Vault;
        use std::fs;
        use std::sync::Arc;

        let temp = tempfile::tempdir().unwrap();
        let appdata = temp.path().join("appdata");
        let root = temp.path().join("vault");
        fs::create_dir_all(&appdata).unwrap();
        fs::create_dir_all(&root).unwrap();

        // Simulate an unreadable participant registry on a cold Core. The
        // primary File Gate already refused; previously MCP mkdir bypassed
        // it and left a new folder as a side effect.
        fs::write(appdata.join("documents.sqlite3"), b"invalid sqlite").unwrap();
        let core = Core::open(&appdata, Arc::new(|_: CoreEvent| {}));
        let root = fs::canonicalize(root).unwrap();
        core.ui_state.resolve_workspace(root.to_str().unwrap(), 1).unwrap();
        let vault = Vault { root: root.clone(), visible: true };

        assert!(create_one(&core, &vault, "New/Nested.md", "body", None).is_err());
        assert!(!root.join("New").exists());

        let old_note = root.join("Original.md");
        fs::write(&old_note, b"untouched original").unwrap();
        let target = root.join("Moved").join("Original.md");
        assert!(move_inside_vault(&core, &vault, &old_note, target).is_err());
        assert!(!root.join("Moved").exists());
        assert_eq!(fs::read(&old_note).unwrap(), b"untouched original");
    }

