    use super::{
        adopt_quantum_history, history_dir, history_root, latest_text, names, remove_expired,
        versions, write_name, write_version, DAY,
    };
    use crate::history::milestone::{Snapshot, Source};
    use std::fs;
    use std::path::Path;
    use std::time::{Duration, SystemTime, UNIX_EPOCH};

    fn snapshot(text: &str, source: Source, seconds: u64) -> Snapshot<'static> {
        Snapshot {
            text: text.to_owned().into(),
            source,
            at: UNIX_EPOCH + Duration::from_secs(seconds),
        }
    }

    #[cfg(unix)]
    #[test]
    fn retention_refuses_linked_aquilum_root_and_nested_history_aliases() {
        use std::os::unix::fs::symlink;
        let vault = tempfile::tempdir().unwrap();
        let outside = tempfile::tempdir().unwrap();
        let history = outside.path().join("history");
        let outside_note = history.join("Приватная.md");
        fs::create_dir_all(&outside_note).unwrap();
        let now = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_secs();
        let version = write_version(
            &outside_note, "test", &snapshot("must survive", Source::Me, now - 40 * DAY.as_secs())
        ).unwrap();
        symlink(outside.path(), vault.path().join(".aquilum")).unwrap();
        assert_eq!(remove_expired(vault.path(), 30), 0);
        assert!(version.is_file());
        fs::remove_file(vault.path().join(".aquilum")).unwrap();

        let inner = vault.path().join(".aquilum");
        fs::create_dir(&inner).unwrap();
        symlink(&history, inner.join("history")).unwrap();
        assert_eq!(remove_expired(vault.path(), 30), 0);
        assert!(version.is_file());
        fs::remove_file(inner.join("history")).unwrap();

        let genuine = history_root(vault.path());
        fs::create_dir_all(&genuine).unwrap();
        let good = genuine.join("Нормальная.md");
        fs::create_dir(&good).unwrap();
        let good_version = write_version(
            &good, "test", &snapshot("should remain on failed scan", Source::Me, now - 40 * DAY.as_secs())
        ).unwrap();
        symlink(&outside_note, genuine.join("Ссылка.md")).unwrap();
        assert_eq!(remove_expired(vault.path(), 30), 0);
        assert!(version.is_file());
        assert!(good_version.is_file(), "no partial retention on unsafe tree");
    }

    #[cfg(unix)]
    #[test]
    fn migration_refuses_legacy_and_destination_aliases_without_moving_bytes() {
        use std::os::unix::fs::symlink;
        let vault = tempfile::tempdir().unwrap();
        let outside = tempfile::tempdir().unwrap();
        let source_dir = outside.path().join("history").join("Имя.md");
        fs::create_dir_all(&source_dir).unwrap();
        let source = source_dir.join("1_test_me.md");
        fs::write(&source, "original content").unwrap();

        symlink(outside.path(), vault.path().join(".quantum")).unwrap();
        adopt_quantum_history(vault.path());
        assert!(source.exists());
        assert!(!vault.path().join(".aquilum").exists());
        fs::remove_file(vault.path().join(".quantum")).unwrap();

        let legacy_dir = vault.path().join(".quantum/history/Имя.md");
        fs::create_dir_all(&legacy_dir).unwrap();
        let local_source = legacy_dir.join("1_test_me.md");
        fs::write(&local_source, "local original").unwrap();
        symlink(outside.path(), vault.path().join(".aquilum")).unwrap();
        adopt_quantum_history(vault.path());
        assert_eq!(fs::read_to_string(&local_source).unwrap(), "local original");
        assert_eq!(fs::read_to_string(&source).unwrap(), "original content");
        fs::remove_file(vault.path().join(".aquilum")).unwrap();

        let target_root = history_root(vault.path());
        fs::create_dir_all(&target_root).unwrap();
        symlink(&source_dir, target_root.join("Имя.md")).unwrap();
        adopt_quantum_history(vault.path());
        assert!(local_source.exists(), "migration must abort at nested target aliases");
        assert_eq!(fs::read_to_string(&source).unwrap(), "original content");
    }

    #[cfg(windows)]
    #[test]
    fn windows_retention_and_migration_refuse_ntfs_junction_roots() {
        use std::process::Command;
        fn junction(link: &Path, destination: &Path) {
            let output = Command::new("cmd")
                .arg("/C").arg("mklink").arg("/J").arg(link).arg(destination)
                .output().unwrap();
            assert!(output.status.success(), "mklink /J failed: {}",
                String::from_utf8_lossy(&output.stderr));
        }

        let vault = tempfile::tempdir().unwrap();
        let outside = tempfile::tempdir().unwrap();
        let now = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_secs();
        let foreign_dir = outside.path().join("history").join("Idea.md");
        fs::create_dir_all(&foreign_dir).unwrap();
        let foreign_file = write_version(
            &foreign_dir, "win", &snapshot("external", Source::Me, now - 40 * DAY.as_secs())
        ).unwrap();

        junction(&vault.path().join(".aquilum"), outside.path());
        assert_eq!(remove_expired(vault.path(), 30), 0);
        assert!(foreign_file.exists());
        fs::remove_dir(vault.path().join(".aquilum")).unwrap();

        junction(&vault.path().join(".quantum"), outside.path());
        adopt_quantum_history(vault.path());
        assert!(foreign_file.exists());
        assert!(!vault.path().join(".aquilum").exists());
        fs::remove_dir(vault.path().join(".quantum")).unwrap();

        let target_history = history_root(vault.path());
        fs::create_dir_all(&target_history).unwrap();
        let internal_legacy = vault.path().join(".quantum").join("history").join("Idea.md");
        fs::create_dir_all(&internal_legacy).unwrap();
        let internal_file = internal_legacy.join("1_win_me.md");
        fs::write(&internal_file, "local").unwrap();
        junction(&target_history.join("Idea.md"), &foreign_dir);
        adopt_quantum_history(vault.path());
        assert!(internal_file.exists(), "junctions in destination must block migration");
        assert_eq!(fs::read_to_string(&foreign_file).unwrap(), "external");
        fs::remove_dir(target_history.join("Idea.md")).unwrap();
    }

    #[test]
    fn history_kept_under_the_quantum_name_moves_to_aquilum_without_overwriting() {
        let vault = tempfile::tempdir().unwrap();
        let legacy = vault.path().join(".quantum/history/Идея.md");
        fs::create_dir_all(&legacy).unwrap();
        fs::write(legacy.join("1_dev_me.md"), "старая").unwrap();
        fs::write(legacy.join("2_dev_me.md"), "из quantum").unwrap();
        let current = history_dir(vault.path(), Path::new("Идея.md"));
        fs::create_dir_all(&current).unwrap();
        fs::write(current.join("2_dev_me.md"), "уже в aquilum").unwrap();

        adopt_quantum_history(vault.path());

        assert_eq!(fs::read_to_string(current.join("1_dev_me.md")).unwrap(), "старая");
        assert_eq!(fs::read_to_string(current.join("2_dev_me.md")).unwrap(), "уже в aquilum");
        assert!(legacy.join("2_dev_me.md").exists());
        assert!(!legacy.join("1_dev_me.md").exists());
    }

    #[test]
    fn the_history_folder_repeats_the_note_path() {
        let vault = Path::new("C:/База");
        assert_eq!(
            history_dir(vault, Path::new("Проекты/Идея.md")),
            vault.join(".aquilum").join("history").join("Проекты/Идея.md")
        );
    }

    #[test]
    fn versions_are_separate_files_ordered_by_time_and_never_overwritten() {
        let directory = tempfile::tempdir().unwrap();
        let dir = history_dir(directory.path(), Path::new("Идея.md"));
        write_version(&dir, "aaaa", &snapshot("второй", Source::Agent, 20)).unwrap();
        write_version(&dir, "aaaa", &snapshot("первый", Source::Me, 10)).unwrap();
        let clash = write_version(&dir, "aaaa", &snapshot("тот же миг", Source::Agent, 20)).unwrap();

        let found = versions(&dir);

        assert_eq!(found.iter().map(|version| version.source).collect::<Vec<_>>(), [Source::Me, Source::Agent, Source::Agent]);
        assert_eq!(dir.join(&found[2].id), clash);
        assert_eq!(found[2].at_ms, 20_001, "совпавшее имя сдвигает миллисекунду, а не перезаписывает файл");
        assert_eq!(latest_text(&dir).as_deref(), Some("тот же миг"));
    }

    #[test]
    fn different_sources_from_one_device_in_one_millisecond_keep_write_order() {
        let directory = tempfile::tempdir().unwrap();
        let dir = history_dir(directory.path(), Path::new("same-millisecond.md"));
        let at = UNIX_EPOCH + Duration::from_millis(5);
        let make = |text: &str, source| Snapshot { text: text.to_owned().into(), source, at };
        let first = write_version(&dir, "dev", &make("first", Source::Agent)).unwrap();
        let second = write_version(&dir, "dev", &make("second", Source::Me)).unwrap();
        let found = versions(&dir);
        assert_eq!(found.len(), 2);
        assert_eq!(found[0].id, first.file_name().unwrap().to_string_lossy());
        assert_eq!(found[1].id, second.file_name().unwrap().to_string_lossy());
        assert_eq!((found[0].at_ms, found[1].at_ms), (5, 6));
        assert_eq!(latest_text(&dir).as_deref(), Some("second"));
    }

    #[test]
    fn same_millisecond_start_precedes_edits_without_changing_device_order() {
        let directory = tempfile::tempdir().unwrap();
        let dir = history_dir(directory.path(), Path::new("Идея.md"));
        let at = UNIX_EPOCH + Duration::from_millis(20_000);
        let snapshot = |text: &str, source| Snapshot {
            text: text.to_owned().into(),
            source,
            at,
        };
        write_version(&dir, "bbbb", &snapshot("старт", Source::Start)).unwrap();
        write_version(&dir, "bbbb", &snapshot("правка", Source::Me)).unwrap();
        write_version(&dir, "aaaa", &snapshot("другое устройство", Source::Agent)).unwrap();

        let found = versions(&dir);

        assert_eq!(
            found.iter().map(|version| version.source).collect::<Vec<_>>(),
            [Source::Agent, Source::Start, Source::Me]
        );
        assert_eq!(latest_text(&dir).as_deref(), Some("правка"));
    }

    #[test]
    fn a_restored_version_keeps_the_time_of_its_original() {
        let directory = tempfile::tempdir().unwrap();
        let dir = history_dir(directory.path(), Path::new("Идея.md"));
        let written = write_version(&dir, "aaaa", &snapshot("старое", Source::Restore(10_000), 20)).unwrap();

        let found = versions(&dir);

        let digest = blake3::hash("старое".as_bytes()).to_hex();
        assert_eq!(
            written.file_name().unwrap().to_str().unwrap(),
            format!("{:013}_aaaa_restore-0000000010000~b3-{digest}.md", 20_000)
        );
        assert_eq!((found[0].source, found[0].from_ms), (Source::Restore(10_000), Some(10_000)));
    }

    #[test]
    fn the_latest_name_of_a_version_wins_and_an_empty_one_removes_it() {
        let directory = tempfile::tempdir().unwrap();
        let dir = history_dir(directory.path(), Path::new("Идея.md"));
        let id = write_version(&dir, "aaaa", &snapshot("текст", Source::Me, 10)).unwrap();
        let id = id.file_name().unwrap().to_string_lossy().into_owned();
        let at = |seconds| UNIX_EPOCH + Duration::from_secs(seconds);

        write_name(&dir, "aaaa", &id, " Черновик ", at(20)).unwrap();
        write_name(&dir, "bbbb", &id, "До рефакторинга", at(30)).unwrap();
        assert_eq!(names(&dir).get(&id).map(String::as_str), Some("До рефакторинга"));
        assert!(versions(&dir).len() == 1, "файл названия — не версия");

        write_name(&dir, "aaaa", &id, "", at(40)).unwrap();
        assert!(names(&dir).is_empty());
    }

    #[test]
    fn retention_keeps_named_versions_and_drops_names_of_removed_ones() {
        let directory = tempfile::tempdir().unwrap();
        let dir = history_dir(directory.path(), Path::new("Идея.md"));
        let now = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_secs();
        let old = now - 40 * DAY.as_secs();
        let named = write_version(&dir, "aaaa", &snapshot("важная", Source::Me, old)).unwrap();
        let plain = write_version(&dir, "aaaa", &snapshot("обычная", Source::Me, old + 1)).unwrap();
        let id = |path: &Path| path.file_name().unwrap().to_string_lossy().into_owned();
        write_name(&dir, "aaaa", &id(&named), "Важная", UNIX_EPOCH + Duration::from_secs(old)).unwrap();
        write_name(&dir, "aaaa", &id(&plain), "", UNIX_EPOCH + Duration::from_secs(old)).unwrap();

        assert_eq!(remove_expired(directory.path(), 30), 1);

        assert!(named.exists() && !plain.exists());
        assert_eq!(fs::read_dir(&dir).unwrap().count(), 2, "осталась версия и её название");
    }

    #[test]
    fn two_devices_never_write_the_same_file() {
        let directory = tempfile::tempdir().unwrap();
        let dir = directory.path().join("Идея.md");
        let first = write_version(&dir, "aaaa", &snapshot("с первого", Source::Me, 10)).unwrap();
        let second = write_version(&dir, "bbbb", &snapshot("со второго", Source::Me, 10)).unwrap();
        assert_ne!(first, second);
        assert_eq!(versions(&dir).len(), 2);
    }

    #[test]
    fn retention_removes_versions_older_than_the_limit_by_their_own_time() {
        let directory = tempfile::tempdir().unwrap();
        let old_note = history_dir(directory.path(), Path::new("Архив/Старая.md"));
        let fresh_note = history_dir(directory.path(), Path::new("Свежая.md"));
        let now = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_secs();
        write_version(&old_note, "aaaa", &snapshot("давно", Source::Me, now - 40 * DAY.as_secs())).unwrap();
        write_version(&fresh_note, "aaaa", &snapshot("давно", Source::Me, now - 40 * DAY.as_secs())).unwrap();
        write_version(&fresh_note, "aaaa", &snapshot("вчера", Source::Me, now - DAY.as_secs())).unwrap();
        fs::write(fresh_note.join("заметки.txt"), "чужой файл").unwrap();

        assert_eq!(remove_expired(directory.path(), 0), 0, "ноль — хранить всегда");
        assert_eq!(remove_expired(directory.path(), 30), 2);

        assert!(!history_root(directory.path()).join("Архив").exists(), "опустевшие папки убраны");
        assert_eq!(latest_text(&fresh_note).as_deref(), Some("вчера"));
        assert!(fresh_note.join("заметки.txt").exists(), "трогаются только файлы версий");
    }
