    use super::{HistoryService, NoteWrite};
    use crate::files::trash::{move_to_trash_impl, restore_from_trash_impl, trash_path};
    use crate::history::milestone::Source;
    use crate::history::store::{history_dir, versions};
    use std::fs;
    use std::path::{Path, PathBuf};

    struct Fixture {
        _directory: tempfile::TempDir,
        data: PathBuf,
        vault: PathBuf,
    }

    impl Fixture {
        fn new() -> Self {
            let directory = tempfile::tempdir().unwrap();
            let root = crate::search::paths::canonical_path(directory.path());
            let vault = root.join("vault");
            fs::create_dir_all(&vault).unwrap();
            Self {
                data: root.join("data"),
                vault,
                _directory: directory,
            }
        }

        fn roots(&self) -> Vec<PathBuf> {
            vec![self.vault.clone()]
        }

        fn service(&self) -> HistoryService {
            HistoryService::new(&self.data)
        }

        fn save(&self, history: &HistoryService, note: &Path, text: &str, source: Source) {
            let before = history.disk_before(note, None);
            fs::create_dir_all(note.parent().unwrap()).unwrap();
            fs::write(note, text).unwrap();
            let hash = crate::files::document::hash_bytes(text.as_bytes());
            history.saved(&|| self.roots(), note, NoteWrite { disk_before: before, text, hash: &hash, source, name: None });
        }

        fn history_of(&self, relative: &str) -> PathBuf {
            history_dir(&self.vault, Path::new(relative))
        }
    }

    fn texts(dir: &Path) -> Vec<(String, Source)> {
        versions(dir)
            .into_iter()
            .map(|version| (fs::read_to_string(dir.join(&version.id)).unwrap(), version.source))
            .collect()
    }

    fn write<'a>(text: &'a str, source: Source, hash: &'a str, name: Option<&'a str>) -> NoteWrite<'a> {
        NoteWrite { disk_before: None, text, hash, source, name }
    }

    fn rename(history: &HistoryService, fixture: &Fixture, from: &Path, to: &Path) {
        fs::create_dir_all(to.parent().unwrap()).unwrap();
        fs::rename(from, to).unwrap();
        history.moved(&|| fixture.roots(), from, to);
    }

    #[test]
    fn history_service_serializes_saved_across_distinct_instances() {
        use super::PROCESS_HISTORY_FILES;
        use std::sync::{mpsc, Arc};
        use std::thread;
        use std::time::Duration;

        let fixture = Fixture::new();
        let note = fixture.vault.join("Shared.md");
        fs::write(&note, "existing file").unwrap();
        let vault = fixture.vault.clone();
        let app_data = fixture._directory.path().join("other-app-data");
        let first = Arc::new(fixture.service());
        let second = Arc::new(HistoryService::new(&app_data));
        let recorded = fixture.history_of("Shared.md");

        let held = PROCESS_HISTORY_FILES.lock().unwrap();
        let (ready_tx, ready_rx) = mpsc::channel();
        let (done_tx, done_rx) = mpsc::channel();
        let worker = thread::spawn(move || {
            ready_tx.send(()).unwrap();
            let saved = second.saved(
                &|| vec![vault.clone()],
                &note,
                NoteWrite {
                    disk_before: None,
                    text: "new version",
                    hash: "test-hash",
                    source: Source::Agent,
                    name: None,
                },
            );
            done_tx.send(saved).unwrap();
        });
        ready_rx.recv_timeout(Duration::from_secs(10)).unwrap();
        assert!(matches!(
            done_rx.recv_timeout(Duration::from_millis(150)),
            Err(mpsc::RecvTimeoutError::Timeout)
        ), "a second history service wrote without the process history lock");
        assert!(!recorded.exists(), "history bytes changed while the mutex was held");
        drop(held);

        assert!(done_rx.recv_timeout(Duration::from_secs(30)).unwrap());
        worker.join().unwrap();
        assert_eq!(versions(&recorded).len(), 1);
        drop(first);
    }

    #[test]
    fn history_service_serializes_legacy_migration_and_retention() {
        use super::PROCESS_HISTORY_FILES;
        use std::sync::{mpsc, Arc};
        use std::thread;
        use std::time::Duration;

        let fixture = Fixture::new();
        let old = fixture.vault.join(".quantum/history/Legacy.md/1_device_me.md");
        fs::create_dir_all(old.parent().unwrap()).unwrap();
        fs::write(&old, "legacy bytes").unwrap();
        let expected = fixture.history_of("Legacy.md").join("1_device_me.md");
        let vault = fixture.vault.clone();
        let first = Arc::new(fixture.service());
        let second = Arc::new(HistoryService::new(&fixture._directory.path().join("other-app-data")));

        let held = PROCESS_HISTORY_FILES.lock().unwrap();
        let (ready_tx, ready_rx) = mpsc::channel();
        let (done_tx, done_rx) = mpsc::channel();
        let worker = thread::spawn(move || {
            ready_tx.send(()).unwrap();
            done_tx.send(second.maintain_retention(&vault, 0)).unwrap();
        });
        ready_rx.recv_timeout(Duration::from_secs(10)).unwrap();
        assert!(matches!(
            done_rx.recv_timeout(Duration::from_millis(150)),
            Err(mpsc::RecvTimeoutError::Timeout)
        ), "migration ignored the shared history lock");
        assert!(old.exists());
        assert!(!expected.exists());
        drop(held);

        assert_eq!(done_rx.recv_timeout(Duration::from_secs(30)).unwrap().unwrap(), 0);
        worker.join().unwrap();
        assert_eq!(fs::read(&expected).unwrap(), b"legacy bytes");
        assert!(!old.exists());
        drop(first);
    }

    #[cfg(unix)]
    #[test]
    fn history_service_rejects_symlinked_history_root_for_reads_and_writes() {
        use std::os::unix::fs::symlink;
        let fixture = Fixture::new();
        let outside = tempfile::tempdir().unwrap();
        let foreign = outside.path().join("history/Идея.md");
        fs::create_dir_all(&foreign).unwrap();
        let private = foreign.join("0000000000001_other_me.md");
        fs::write(&private, "private foreign history").unwrap();
        symlink(outside.path(), fixture.vault.join(".aquilum")).unwrap();
        let history = fixture.service();
        let note = fixture.vault.join("Идея.md");
        fs::write(&note, "local note").unwrap();
        assert!(!history.saved(&|| fixture.roots(), &note, write("local edit", Source::Agent, "hash", None)));
        assert_eq!(history.page(&|| fixture.roots(), &note, 0, 20).total, 0);
        assert!(history.name(&|| fixture.roots(), &note, None, "foreign").is_none());
        assert_eq!(fs::read_to_string(&private).unwrap(), "private foreign history");
        assert_eq!(fs::read_dir(&foreign).unwrap().count(), 1);
        fs::remove_file(fixture.vault.join(".aquilum")).unwrap();
        assert!(history.saved(&|| fixture.roots(), &note, write("local edit", Source::Agent, "hash", None)));
        assert_eq!(versions(&fixture.history_of("Идея.md")).len(), 1);
    }

    #[cfg(unix)]
    #[test]
    fn history_service_rejects_nested_symlink_move_and_write_targets() {
        use std::os::unix::fs::symlink;
        let fixture = Fixture::new();
        let outside = tempfile::tempdir().unwrap();
        let history = fixture.service();
        let old = fixture.vault.join("Старое.md");
        fixture.save(&history, &old, "safe version", Source::Agent);
        let original_dir = fixture.history_of("Старое.md");
        let target = fixture.vault.join("Linked/Новая.md");
        let history_root = fixture.history_of("");
        symlink(outside.path(), history_root.join("Linked")).unwrap();

        history.moved(&|| fixture.roots(), &old, &target);
        assert_eq!(texts(&original_dir), [("safe version".to_owned(), Source::Agent)]);
        assert_eq!(fs::read_dir(outside.path()).unwrap().count(), 0);
        assert!(!history.saved(&|| fixture.roots(), &target, write("do not leak", Source::Agent, "hash", None)));
        assert_eq!(fs::read_dir(outside.path()).unwrap().count(), 0);
    }

    #[cfg(windows)]
    #[test]
    fn history_service_rejects_junction_root_and_nested_write_targets() {
        use std::process::Command;
        fn junction(link: &Path, target: &Path) {
            let output = Command::new("cmd")
                .arg("/C")
                .arg("mklink")
                .arg("/J")
                .arg(link)
                .arg(target)
                .output()
                .unwrap();
            assert!(
                output.status.success(),
                "mklink /J failed: {}",
                String::from_utf8_lossy(&output.stderr)
            );
        }
        let fixture = Fixture::new();
        let outside = tempfile::tempdir().unwrap();
        let history = fixture.service();
        let note = fixture.vault.join("Идея.md");
        fs::write(&note, "local").unwrap();
        let history_root = fixture.vault.join(".aquilum");
        junction(&history_root, outside.path());
        assert!(!history.saved(&|| fixture.roots(), &note, write("blocked", Source::Agent, "hash", None)));
        assert_eq!(fs::read_dir(outside.path()).unwrap().count(), 0);
        fs::remove_dir(&history_root).unwrap();

        let nested = fixture.history_of("");
        fs::create_dir_all(&nested).unwrap();
        junction(&nested.join("Идея.md"), outside.path());
        assert!(!history.saved(&|| fixture.roots(), &note, write("still blocked", Source::Agent, "hash", None)));
        assert_eq!(fs::read_dir(outside.path()).unwrap().count(), 0);
        fs::remove_dir(nested.join("Идея.md")).unwrap();
        assert!(history.saved(&|| fixture.roots(), &note, write("local", Source::Agent, "hash", None)));
        assert_eq!(versions(&fixture.history_of("Идея.md")).len(), 1);
    }

    #[test]
    fn history_failure_on_initial_baseline_preserves_original_for_retry() {
        use super::HistoryFault;
        let fixture = Fixture::new();
        let history = fixture.service();
        let note = fixture.vault.join("Первый.md");
        fs::write(&note, "before primary save").unwrap();
        let captured = history.disk_before(&note, None);
        fs::write(&note, "first edit committed").unwrap();

        history.fail_once(HistoryFault::CreateVersion);
        let failed = history.try_saved(
            &|| fixture.roots(),
            &note,
            NoteWrite {
                disk_before: captured,
                text: "first edit committed",
                hash: "first-hash",
                source: Source::Me,
                name: None,
            },
        ).unwrap_err();
        assert_eq!(failed.action, "write baseline");
        assert!(versions(&fixture.history_of("Первый.md")).is_empty());
        let key = crate::search::paths::identity(&note);
        let state = history.lock();
        let pending = state.notes.get(&key).unwrap();
        assert!(pending.written_hash.is_none());
        assert!(pending.last_edit.is_none());
        assert_eq!(pending.pending_before.as_ref().unwrap().0, "before primary save");
        drop(state);

        let new_capture = history.disk_before(&note, None);
        fs::write(&note, "retry after failure").unwrap();
        assert!(history.try_saved(
            &|| fixture.roots(),
            &note,
            NoteWrite {
                disk_before: new_capture,
                text: "retry after failure",
                hash: "retry-hash",
                source: Source::Me,
                name: None,
            },
        ).unwrap());
        assert_eq!(
            texts(&fixture.history_of("Первый.md")),
            [
                ("before primary save".to_owned(), Source::Start),
                ("retry after failure".to_owned(), Source::Me),
            ]
        );
        assert!(history.lock().notes.get(&key).unwrap().pending_before.is_none());
    }

    #[test]
    fn history_failed_update_does_not_advance_hash_or_coalescing_state() {
        use super::HistoryFault;
        let fixture = Fixture::new();
        let history = fixture.service();
        let note = fixture.vault.join("Черновик.md");
        assert!(history.try_saved(&|| fixture.roots(), &note, write("one", Source::Me, "hash-1", None)).unwrap());
        let key = crate::search::paths::identity(&note);
        let original_edit = history.lock().notes.get(&key).unwrap().last_edit;
        history.fail_once(HistoryFault::UpdateVersion);
        let error = history.try_saved(
            &|| fixture.roots(), &note, write("two", Source::Me, "hash-2", None)
        ).unwrap_err();
        assert_eq!(error.action, "update version");
        assert_eq!(texts(&fixture.history_of("Черновик.md")), [("one".to_owned(), Source::Me)]);
        {
            let state = history.lock();
            let note = state.notes.get(&key).unwrap();
            assert_eq!(note.written_hash.as_deref(), Some("hash-1"));
            assert_eq!(note.last_edit, original_edit);
        }
        assert!(history.try_saved(
            &|| fixture.roots(), &note, write("three", Source::Me, "hash-3", None)
        ).unwrap());
        assert_eq!(texts(&fixture.history_of("Черновик.md")), [("three".to_owned(), Source::Me)]);
    }

    #[test]
    fn history_failed_name_write_is_not_reported_as_changed_and_can_retry() {
        use super::HistoryFault;
        let fixture = Fixture::new();
        let history = fixture.service();
        let note = fixture.vault.join("Имена.md");
        assert!(history.try_saved(
            &|| fixture.roots(), &note, write("original", Source::Agent, "hash-1", None)
        ).unwrap());
        history.fail_once(HistoryFault::NameVersion);
        let error = history.try_saved(
            &|| fixture.roots(), &note, write("original", Source::Agent, "hash-1", Some("draft"))
        ).unwrap_err();
        assert_eq!(error.action, "write version name");
        assert!(history.page(&|| fixture.roots(), &note, 0, 10).versions[0].name.is_none());
        assert!(history.try_saved(
            &|| fixture.roots(), &note, write("original", Source::Agent, "hash-1", Some("draft"))
        ).unwrap());
        assert_eq!(
            history.page(&|| fixture.roots(), &note, 0, 10).versions[0].name.as_deref(),
            Some("draft")
        );
    }

    #[test]
    fn history_failed_revert_never_claims_removed_version() {
        use super::HistoryFault;
        let fixture = Fixture::new();
        let history = fixture.service();
        let note = fixture.vault.join("Откат.md");
        assert!(history.try_saved(
            &|| fixture.roots(), &note, write("first", Source::Agent, "hash-1", None)
        ).unwrap());
        assert!(history.try_saved(
            &|| fixture.roots(), &note, write("second", Source::Me, "hash-2", None)
        ).unwrap());
        history.fail_once(HistoryFault::RemoveVersion);
        let error = history.try_saved(
            &|| fixture.roots(), &note, write("first", Source::Me, "hash-3", None)
        ).unwrap_err();
        assert_eq!(error.action, "remove version");
        assert_eq!(texts(&fixture.history_of("Откат.md")).len(), 2);
        assert!(history.try_saved(
            &|| fixture.roots(), &note, write("first", Source::Me, "hash-3", None)
        ).unwrap());
        assert_eq!(texts(&fixture.history_of("Откат.md")), [("first".to_owned(), Source::Agent)]);
    }

    #[test]
    fn typing_creates_baseline_and_coalesces_subsequent_typing() {
        let fixture = Fixture::new();
        let history = fixture.service();
        let note = fixture.vault.join("Идея.md");
        fs::write(&note, "было").unwrap();

        fixture.save(&history, &note, "было и", Source::Me);
        fixture.save(&history, &note, "было и стало", Source::Me);

        assert_eq!(
            texts(&fixture.history_of("Идея.md")),
            [("было".to_owned(), Source::Start), ("было и стало".to_owned(), Source::Me)]
        );
    }

    #[test]
    fn every_agent_edit_becomes_a_version() {
        let fixture = Fixture::new();
        let history = fixture.service();
        let note = fixture.vault.join("Агент.md");

        fixture.save(&history, &note, "от агента", Source::Agent);
        fixture.save(&history, &note, "от агента и снова", Source::Agent);

        assert_eq!(
            texts(&fixture.history_of("Агент.md")),
            [("от агента".to_owned(), Source::Agent), ("от агента и снова".to_owned(), Source::Agent)]
        );
    }

    #[test]
    fn history_cross_vault_service_direct_call_cannot_write_source_only_intent() {
        let fixture = Fixture::new();
        let history = fixture.service();
        let source = fixture.vault.join("Direct.md");
        fixture.save(&history, &source, "keep this version", Source::Agent);
        let target_vault = fixture._directory.path().join("second-vault");
        fs::create_dir_all(&target_vault).unwrap();
        let target_vault = fs::canonicalize(target_vault).unwrap();
        let target = target_vault.join("Direct.md");
        let before = fixture.history_of("Direct.md");
        assert_eq!(versions(&before).len(), 1);

        let err = history.try_moved(
            &|| vec![fixture.vault.clone(), target_vault.clone()],
            &source,
            &target,
        ).unwrap_err();
        assert_eq!(err.action, "move history");
        assert!(!err.may_have_partial_files);
        assert!(source.exists(), "the primary note was not touched");
        assert_eq!(versions(&before).len(), 1);
        assert!(!history_dir(&target_vault, Path::new("Direct.md")).exists());
        assert!(!crate::history::recovery::marker_path(&fixture.vault).exists());
        assert!(!crate::history::recovery::marker_path(&target_vault).exists());
    }

    #[test]
    fn history_recovery_manifest_survives_state_loss_and_verifies_all_version_bytes() {
        use super::{HistoryFault, PROCESS_HISTORY_FILES};
        let fixture = Fixture::new();
        let first = fixture.service();
        let old = fixture.vault.join("Durable.md");
        let new = fixture.vault.join("Durable-new.md");
        fixture.save(&first, &old, "first version", Source::Agent);
        fixture.save(&first, &old, "second version", Source::Agent);
        fs::rename(&old, &new).unwrap();

        first.fail_once(HistoryFault::MoveAfterOneFile);
        assert!(first.try_moved(&|| fixture.roots(), &old, &new).is_err());
        assert!(crate::history::recovery::pending(&fixture.vault).unwrap());

        // Simulate process restart by discarding only THIS transfer's
        // process-local quarantine, not other concurrent tests' entries.
        let mut process = PROCESS_HISTORY_FILES.lock().unwrap();
        process.blocked.remove(&crate::search::paths::identity(&old));
        process.blocked.remove(&crate::search::paths::identity(&new));
        drop(process);
        let reopened = fixture.service();
        assert_eq!(reopened.page(&|| fixture.roots(), &new, 0, 10).total, 0);
        assert_eq!(
            reopened.try_saved(&|| fixture.roots(), &new, write("forbidden", Source::Agent, "hash", None))
                .unwrap_err().action,
            "history relocation pending"
        );
        assert!(reopened.maintain_retention(&fixture.vault, 30).is_err());

        let target = fixture.history_of("Durable-new.md");
        let moved = fs::read_dir(&target).unwrap().next().unwrap().unwrap().path();
        let saved = fs::read(&moved).unwrap();
        fs::remove_file(&moved).unwrap();

        // Source may be absent or incomplete: it is NEVER evidence of
        // completion unless all recorded filenames and BLAKE3 digests match.
        assert!(reopened.try_moved(&|| fixture.roots(), &old, &new).is_err());
        assert!(crate::history::recovery::pending(&fixture.vault).unwrap());
        fs::write(&moved, &saved).unwrap();

        reopened.try_moved(&|| fixture.roots(), &old, &new).unwrap();
        assert!(!crate::history::recovery::pending(&fixture.vault).unwrap());
        assert_eq!(reopened.page(&|| fixture.roots(), &new, 0, 10).total, 2);
        assert!(!fixture.history_of("Durable.md").exists());
        assert!(reopened.maintain_retention(&fixture.vault, 0).is_ok());
    }

    #[test]
    fn history_corrupt_recovery_marker_denies_reopened_core() {
        use super::{HistoryFault, PROCESS_HISTORY_FILES};
        let fixture = Fixture::new();
        let first = fixture.service();
        let old = fixture.vault.join("Broken.md");
        let new = fixture.vault.join("Broken-new.md");
        fixture.save(&first, &old, "version", Source::Agent);
        fs::rename(&old, &new).unwrap();
        first.fail_once(HistoryFault::MoveBefore);
        assert!(first.try_moved(&|| fixture.roots(), &old, &new).is_err());
        let marker = crate::history::recovery::marker_path(&fixture.vault);
        fs::write(&marker, b"{not-json").unwrap();

        let mut process = PROCESS_HISTORY_FILES.lock().unwrap();
        process.blocked.remove(&crate::search::paths::identity(&old));
        process.blocked.remove(&crate::search::paths::identity(&new));
        drop(process);
        let second = fixture.service();
        assert!(crate::history::recovery::pending(&fixture.vault).is_err());
        assert!(second.page(&|| fixture.roots(), &new, 0, 10).versions.is_empty());
        assert!(second.try_saved(&|| fixture.roots(), &new, write("blocked", Source::Agent, "hash", None)).is_err());
        assert!(second.try_moved(&|| fixture.roots(), &old, &new).is_err());
        assert!(marker.exists(), "corrupt recovery marker must never be deleted automatically");
    }

    #[test]
    fn history_move_failure_does_not_retarget_cached_version_path() {
        use super::HistoryFault;
        let fixture = Fixture::new();
        let history = fixture.service();
        let old = fixture.vault.join("Old.md");
        let new = fixture.vault.join("New.md");
        fixture.save(&history, &old, "first", Source::Agent);
        fixture.save(&history, &old, "second", Source::Agent);
        fs::rename(&old, &new).unwrap();
        let original = fixture.history_of("Old.md");
        let target = fixture.history_of("New.md");
        let source_key = crate::search::paths::identity(&old);
        let target_key = crate::search::paths::identity(&new);

        history.fail_once(HistoryFault::MoveBefore);
        let error = history.try_moved(&|| fixture.roots(), &old, &new).unwrap_err();
        assert_eq!(error.action, "move history");
        assert!(error.may_have_partial_files);
        assert!(original.is_dir());
        assert!(!target.exists());
        assert_eq!(history.lock().notes.get(&source_key).unwrap().dir, original);
        assert!(!history.lock().notes.contains_key(&target_key));
        assert!(history.page(&|| fixture.roots(), &new, 0, 10).versions.is_empty());
        assert_eq!(history.try_saved(
            &|| fixture.roots(), &new, write("should not fork", Source::Agent, "hash", None)
        ).unwrap_err().action, "history relocation pending");

        history.try_moved(&|| fixture.roots(), &old, &new).unwrap();
        assert!(!original.exists());
        assert_eq!(texts(&target), [
            ("first".to_owned(), Source::Agent), ("second".to_owned(), Source::Agent)
        ]);
        assert_eq!(history.lock().notes.get(&target_key).unwrap().dir, target);
        assert!(!history.lock().notes.contains_key(&source_key));
        assert_eq!(history.page(&|| fixture.roots(), &new, 0, 10).total, 2);
    }

    #[test]
    fn history_move_partial_failure_quarantines_both_trees_across_cores() {
        use super::HistoryFault;
        let fixture = Fixture::new();
        let first = fixture.service();
        let second = HistoryService::new(&fixture._directory.path().join("other-data"));
        let old = fixture.vault.join("Partial.md");
        let new = fixture.vault.join("Recovered.md");
        fixture.save(&first, &old, "version one", Source::Agent);
        fixture.save(&first, &old, "version two", Source::Agent);
        fs::rename(&old, &new).unwrap();
        let source = fixture.history_of("Partial.md");
        let target = fixture.history_of("Recovered.md");

        first.fail_once(HistoryFault::MoveAfterOneFile);
        let failure = first.try_moved(&|| fixture.roots(), &old, &new).unwrap_err();
        assert!(failure.may_have_partial_files);
        assert_eq!(versions(&source).len(), 1);
        assert_eq!(versions(&target).len(), 1);
        assert_eq!(first.page(&|| fixture.roots(), &old, 0, 10).total, 0);
        assert_eq!(second.page(&|| fixture.roots(), &new, 0, 10).total, 0);
        assert_eq!(second.try_saved(
            &|| fixture.roots(), &new, write("cannot fork", Source::Agent, "new-hash", None)
        ).unwrap_err().action, "history relocation pending");
        assert!(first.try_moved(
            &|| fixture.roots(), &old, &fixture.vault.join("Unrelated.md")
        ).is_err());
        assert!(first.maintain_retention(&fixture.vault, 30).is_err());
        let unrelated = fixture._directory.path().join("other-workspace");
        fs::create_dir_all(&unrelated).unwrap();
        assert_eq!(second.maintain_retention(&unrelated, 0).unwrap(), 0);

        first.try_moved(&|| fixture.roots(), &old, &new).unwrap();
        assert!(!source.exists());
        assert_eq!(texts(&target), [
            ("version one".to_owned(), Source::Agent),
            ("version two".to_owned(), Source::Agent),
        ]);
        assert_eq!(second.page(&|| fixture.roots(), &new, 0, 10).total, 2);
        assert_eq!(first.maintain_retention(&fixture.vault, 0).unwrap(), 0);
    }

    #[test]
    fn history_move_trash_failure_keeps_original_cache_until_retry() {
        use super::HistoryFault;
        let fixture = Fixture::new();
        let history = fixture.service();
        let note = fixture.vault.join("TrashMe.md");
        fixture.save(&history, &note, "kept history", Source::Agent);
        let trashed = move_to_trash_impl(&fixture.vault, &note).unwrap().root;
        let original = fixture.history_of("TrashMe.md");
        let target = history_dir(&trash_path(&fixture.vault), Path::new("TrashMe.md"));
        let source_key = crate::search::paths::identity(&note);

        history.fail_once(HistoryFault::MoveBefore);
        let err = history.try_trashed(&|| fixture.roots(), &note, &trashed).unwrap_err();
        assert_eq!(err.action, "trash history");
        assert!(original.exists());
        assert!(!target.exists());
        assert_eq!(history.lock().notes.get(&source_key).unwrap().dir, original);
        history.try_trashed(&|| fixture.roots(), &note, &trashed).unwrap();
        assert!(!original.exists());
        assert_eq!(texts(&target), [("kept history".to_owned(), Source::Agent)]);
        assert!(history.lock().notes.get(&source_key).is_none());
        assert_eq!(history.lock().notes.get(&crate::search::paths::identity(&trashed)).unwrap().dir, target);
    }

    #[test]
    fn history_move_restore_failure_keeps_trash_cache_until_retry() {
        use super::HistoryFault;
        let fixture = Fixture::new();
        let history = fixture.service();
        let note = fixture.vault.join("RestoreMe.md");
        fixture.save(&history, &note, "recover this", Source::Agent);
        let trashed = move_to_trash_impl(&fixture.vault, &note).unwrap().root;
        history.try_trashed(&|| fixture.roots(), &note, &trashed).unwrap();
        let restored = restore_from_trash_impl(&fixture.vault, &trashed).unwrap().root;
        let trash_dir = history_dir(&trash_path(&fixture.vault), Path::new("RestoreMe.md"));
        let restored_dir = fixture.history_of("RestoreMe.md");
        let source_key = crate::search::paths::identity(&trashed);

        history.fail_once(HistoryFault::MoveBefore);
        let err = history.try_restored(&|| fixture.roots(), &trashed, &restored).unwrap_err();
        assert_eq!(err.action, "restore history");
        assert!(trash_dir.exists());
        assert!(!restored_dir.exists());
        assert_eq!(history.lock().notes.get(&source_key).unwrap().dir, trash_dir);
        assert_eq!(history.try_saved(
            &|| fixture.roots(), &restored, write("must wait", Source::Agent, "hash", None)
        ).unwrap_err().action, "history relocation pending");

        history.try_restored(&|| fixture.roots(), &trashed, &restored).unwrap();
        assert!(!trash_dir.exists());
        assert_eq!(texts(&restored_dir), [("recover this".to_owned(), Source::Agent)]);
        assert!(history.lock().notes.get(&source_key).is_none());
        assert_eq!(history.page(&|| fixture.roots(), &restored, 0, 10).total, 1);
    }

    #[test]
    fn the_history_follows_a_renamed_note() {
        let fixture = Fixture::new();
        let history = fixture.service();
        let old = fixture.vault.join("Старое.md");
        let new = fixture.vault.join("Проекты").join("Новое.md");
        fixture.save(&history, &old, "текст", Source::Agent);

        rename(&history, &fixture, &old, &new);
        fixture.save(&history, &new, "текст дальше", Source::Agent);

        assert_eq!(
            texts(&fixture.history_of("Проекты/Новое.md")),
            [("текст".to_owned(), Source::Agent), ("текст дальше".to_owned(), Source::Agent)]
        );
        assert!(!fixture.history_of("Старое.md").exists());
    }

    #[test]
    fn a_rename_that_changes_only_the_case_keeps_the_history() {
        let fixture = Fixture::new();
        let history = fixture.service();
        let old = fixture.vault.join("идея.md");
        let new = fixture.vault.join("Идея.md");
        fixture.save(&history, &old, "текст", Source::Agent);
        fixture.save(&history, &old, "текст!", Source::Agent);

        rename(&history, &fixture, &old, &new);

        assert_eq!(
            texts(&fixture.history_of("Идея.md")),
            [("текст".to_owned(), Source::Agent), ("текст!".to_owned(), Source::Agent)]
        );
        let names = fs::read_dir(fixture.history_of(""))
            .unwrap()
            .map(|entry| entry.unwrap().file_name())
            .collect::<Vec<_>>();
        assert_eq!(names, ["Идея.md"]);
    }

    #[test]
    fn a_renamed_folder_leaves_no_empty_history_folders() {
        let fixture = Fixture::new();
        let history = fixture.service();
        for name in ["А.md", "Б.md"] {
            let note = fixture.vault.join("Старая").join(name);
            fixture.save(&history, &note, name, Source::Agent);
            fixture.save(&history, &note, &format!("{name}!"), Source::Agent);
        }
        fs::rename(fixture.vault.join("Старая"), fixture.vault.join("Новая")).unwrap();

        for name in ["А.md", "Б.md"] {
            history.moved(&|| fixture.roots(), &fixture.vault.join("Старая").join(name), &fixture.vault.join("Новая").join(name));
        }

        assert!(!fixture.history_of("Старая").exists());
        assert_eq!(
            texts(&fixture.history_of("Новая/Б.md")),
            [("Б.md".to_owned(), Source::Agent), ("Б.md!".to_owned(), Source::Agent)]
        );
    }

    #[test]
    fn the_history_goes_to_the_trash_with_its_note_and_comes_back() {
        let fixture = Fixture::new();
        let history = fixture.service();
        let note = fixture.vault.join("Удаляемая.md");
        fixture.save(&history, &note, "начало", Source::Agent);
        fixture.save(&history, &note, "начало и середина", Source::Me);

        let trashed = move_to_trash_impl(&fixture.vault, &note).unwrap().root;
        history.trashed(&|| fixture.roots(), &note, &trashed);

        let in_trash = history_dir(&trash_path(&fixture.vault), Path::new("Удаляемая.md"));
        assert_eq!(
            texts(&in_trash),
            [("начало".to_owned(), Source::Agent), ("начало и середина".to_owned(), Source::Me)]
        );
        assert!(!fixture.vault.join(".aquilum").exists());

        let restored = restore_from_trash_impl(&fixture.vault, &trashed).unwrap().root;
        history.restored(&|| fixture.roots(), &trashed, &restored);
        fixture.save(&history, &restored, "начало и середина от агента", Source::Agent);

        assert_eq!(
            texts(&fixture.history_of("Удаляемая.md")),
            [
                ("начало".to_owned(), Source::Agent),
                ("начало и середина".to_owned(), Source::Me),
                ("начало и середина от агента".to_owned(), Source::Agent),
            ]
        );
        assert!(!trash_path(&fixture.vault).join(".aquilum").exists());
    }

    #[test]
    fn a_second_copy_in_the_trash_keeps_its_own_history() {
        let fixture = Fixture::new();
        let history = fixture.service();
        let note = fixture.vault.join("Идея.md");
        let mut trashed = Vec::new();
        for text in ["первая", "вторая"] {
            fixture.save(&history, &note, text, Source::Agent);
            fixture.save(&history, &note, &format!("{text}!"), Source::Agent);
            let moved = move_to_trash_impl(&fixture.vault, &note).unwrap().root;
            history.trashed(&|| fixture.roots(), &note, &moved);
            trashed.push(moved);
        }

        let restored = restore_from_trash_impl(&fixture.vault, &trashed[1]).unwrap().root;
        history.restored(&|| fixture.roots(), &trashed[1], &restored);

        assert_eq!(
            texts(&fixture.history_of("Идея.md")),
            [("вторая".to_owned(), Source::Agent), ("вторая!".to_owned(), Source::Agent)]
        );
        let first = history_dir(&trash_path(&fixture.vault), Path::new("Идея.md"));
        assert_eq!(
            texts(&first),
            [("первая".to_owned(), Source::Agent), ("первая!".to_owned(), Source::Agent)]
        );
    }
