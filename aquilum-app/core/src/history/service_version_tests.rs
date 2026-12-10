    #[test]
    fn a_restart_keeps_what_was_on_disk_as_the_starting_text() {
        let fixture = Fixture::new();
        let note = fixture.vault.join("Заметка.md");
        let first = fixture.service();
        fixture.save(&first, &note, "первая", Source::Agent);
        fixture.save(&first, &note, "до закрытия", Source::Agent);

        fs::write(&note, "правка снаружи").unwrap();
        let second = fixture.service();
        fixture.save(&second, &note, "правка снаружи и моя", Source::Me);

        assert_eq!(
            texts(&fixture.history_of("Заметка.md")),
            [
                ("первая".to_owned(), Source::Agent),
                ("до закрытия".to_owned(), Source::Agent),
                ("правка снаружи и моя".to_owned(), Source::Me)
            ]
        );
    }

    #[test]
    fn the_page_lists_past_versions_newest_first_and_a_version_comes_with_the_one_before() {
        let fixture = Fixture::new();
        let history = fixture.service();
        let note = fixture.vault.join("Заметка.md");
        for text in ["первая", "вторая", "третья"] {
            fixture.save(&history, &note, text, Source::Agent);
        }

        let page = history.page(&|| fixture.roots(), &note, 0, 1);

        assert_eq!(page.total, 3);
        let third = history.version(&|| fixture.roots(), &note, Some(&page.versions[0].id)).unwrap();
        assert_eq!((third.text.as_str(), third.previous.as_deref()), ("третья", Some("вторая")));
        let second = history.page(&|| fixture.roots(), &note, 1, 1).versions.remove(0);
        assert_eq!(
            history.version(&|| fixture.roots(), &note, Some(&second.id)).unwrap().previous.as_deref(),
            Some("первая")
        );
        let first = history.page(&|| fixture.roots(), &note, 2, 1).versions.remove(0);
        assert_eq!(history.version(&|| fixture.roots(), &note, Some(&first.id)).unwrap().previous, None);
    }

    #[test]
    fn reading_progress_after_a_restart_adds_no_version() {
        let fixture = Fixture::new();
        let note = fixture.vault.join("Книга.md");
        let first = fixture.service();
        fixture.save(&first, &note, "книга", Source::Agent);
        fixture.save(&first, &note, "книга и заметка", Source::Agent);
        fs::write(&note, "книга и заметка позиция 1").unwrap();

        let history = fixture.service();
        fixture.save(&history, &note, "книга и заметка позиция 2", Source::Reading);

        assert_eq!(
            texts(&fixture.history_of("Книга.md")),
            [("книга".to_owned(), Source::Agent), ("книга и заметка".to_owned(), Source::Agent)]
        );
    }

    #[test]
    fn a_restore_creates_a_restored_version_immediately() {
        let fixture = Fixture::new();
        let history = fixture.service();
        let note = fixture.vault.join("Заметка.md");
        let roots = || fixture.roots();
        fixture.save(&history, &note, "первая", Source::Agent);
        fixture.save(&history, &note, "первая и правка", Source::Me);
        let first = history.page(&roots, &note, 1, 1).versions.remove(0);

        fixture.save(&history, &note, "первая", Source::Restore(first.at_ms));

        assert_eq!(
            texts(&fixture.history_of("Заметка.md")),
            [
                ("первая".to_owned(), Source::Agent),
                ("первая и правка".to_owned(), Source::Me),
                ("первая".to_owned(), Source::Restore(first.at_ms)),
            ]
        );
        let page = history.page(&roots, &note, 0, 10);
        assert_eq!(page.versions[0].from_ms, Some(first.at_ms));
        let current = page.versions.iter().map(|version| version.is_current).collect::<Vec<_>>();
        assert_eq!(current, [true, false, true]);
    }

    #[test]
    fn a_version_gets_a_name_and_latest_can_be_named() {
        let fixture = Fixture::new();
        let history = fixture.service();
        let note = fixture.vault.join("Заметка.md");
        let roots = || fixture.roots();
        fixture.save(&history, &note, "первая", Source::Agent);
        fixture.save(&history, &note, "вторая", Source::Agent);
        let first = history.page(&roots, &note, 1, 1).versions.remove(0);

        assert_eq!(history.name(&roots, &note, Some(&first.id), "Начало"), Some(first.id.clone()));
        assert_eq!(history.name(&roots, &note, Some("0000000000000_aaaaaaaa_me.md"), "Нет"), None);
        let live = history.name(&roots, &note, None, "Черновик").unwrap();

        let page = history.page(&roots, &note, 0, 10);
        let named = page.versions.iter().map(|version| version.name.clone()).collect::<Vec<_>>();
        assert_eq!(named, [Some("Черновик".to_owned()), Some("Начало".to_owned())]);
        assert_eq!(page.versions[0].id, live);
    }

    #[test]
    fn a_write_with_a_name_names_the_version_it_produces() {
        let fixture = Fixture::new();
        let history = fixture.service();
        let note = fixture.vault.join("Заметка.md");
        let roots = || fixture.roots();

        history.saved(&roots, &note, write("от агента", Source::Agent, "1", Some("План")));
        history.saved(&roots, &note, write("от агента", Source::Agent, "1", Some("План, ещё раз")));

        let page = history.page(&roots, &note, 0, 10);
        assert_eq!(page.total, 1);
        assert_eq!(page.versions[0].name.as_deref(), Some("План, ещё раз"));
    }

    #[test]
    fn only_a_listed_version_can_be_read() {
        let fixture = Fixture::new();
        let history = fixture.service();
        let note = fixture.vault.join("Заметка.md");
        fixture.save(&history, &note, "текст", Source::Agent);
        fs::write(fixture.vault.join("Секрет.md"), "не отсюда").unwrap();

        assert!(history.version(&|| fixture.roots(), &note, Some("../../../Секрет.md")).is_none());
        assert!(history.version(&|| fixture.roots(), &note, Some("0000000000000_aaaaaaaa_me.md")).is_none());
    }

    #[test]
    fn p0g3d05_cold_history_version_is_bound_to_one_note_after_service_reopen() {
        let fixture = Fixture::new();
        let note = fixture.vault.join("BoundCold.md");
        let text = "exact immutable external snapshot";
        let hash = blake3::hash(text.as_bytes()).to_hex().to_string();
        let previous = "preserved local version";
        fs::write(&note,text).unwrap();
        let history = fixture.service();
        let result = history.try_saved_impl(
            &||fixture.roots(),&note,
            NoteWrite {
                disk_before:Some((
                    previous.to_owned(),std::time::SystemTime::now(),
                )),
                text,hash:&hash,source:Source::External,name:None,
            },
            true,true,
        ).unwrap();
        let strict = result.verified_version.unwrap();
        let id = strict.version_id().to_owned();
        drop(history);
        // New HistoryService state: no in-memory version witness survives.
        let fresh = fixture.service();
        let cold = fresh.inspect_cold_external_version(
            &||fixture.roots(),&note,&id,&hash,text.len() as u64,
        ).unwrap();
        assert_eq!(cold.registered_root,fixture.vault);
        assert_eq!(cold.note,note);
        assert_eq!(cold.version_id,id);
        assert_eq!(cold.content_hash,hash);
        assert_eq!(cold.content_length,text.len() as u64);
        let unrelated = fixture.vault.join("Other.md");
        fs::write(&unrelated,text).unwrap();
        assert!(fresh.inspect_cold_external_version(
            &||fixture.roots(),&unrelated,&id,&hash,text.len() as u64,
        ).is_err(),"a different note cannot inherit this version");
        assert!(fresh.inspect_cold_external_version(
            &||vec![fixture.vault.join("not-registered")],
            &note,&id,&hash,text.len() as u64,
        ).is_err(),"a different registration cannot inherit this version");
        assert_eq!(fs::read_to_string(&note).unwrap(),text);
    }

    #[test]
    fn p0g3d05_cold_history_rejects_mutation_length_hash_and_non_external_source() {
        let fixture = Fixture::new();
        let note = fixture.vault.join("ColdTamper.md");
        let text = "external version to be inspected";
        let history = fixture.service();
        fixture.save(&history,&note,text,Source::External);
        let id=history.page(&||fixture.roots(),&note,0,1)
            .versions[0].id.clone();
        let hash=blake3::hash(text.as_bytes()).to_hex().to_string();
        let read=|h:&HistoryService| h.inspect_cold_external_version(
            &||fixture.roots(),&note,&id,&hash,text.len() as u64,
        );
        assert!(read(&history).is_ok());
        assert!(history.inspect_cold_external_version(
            &||fixture.roots(),&note,&id,&hash,32*1024*1024+1,
        ).is_err());
        assert!(history.inspect_cold_external_version(
            &||fixture.roots(),&note,&id,&"e".repeat(64),text.len() as u64,
        ).is_err());
        let file=fixture.history_of("ColdTamper.md").join(&id);
        fs::write(&file,"X".repeat(text.len())).unwrap();
        let cold=fixture.service();
        assert!(read(&cold).is_err(),
            "equal-length history mutation must fail after cold-open");

        let local=fixture.vault.join("LocallyTyped.md");
        fixture.save(&history,&local,"local",Source::Agent);
        let version=history.page(&||fixture.roots(),&local,0,1)
            .versions[0].id.clone();
        let localhash=blake3::hash(b"local").to_hex().to_string();
        assert!(cold.inspect_cold_external_version(
            &||fixture.roots(),&local,&version,&localhash,5,
        ).is_err(),"an Agent/Me version must never masquerade as external");
    }

    #[cfg(unix)]
    #[test]
    fn p0g3d05_cold_history_refuses_hardlink_and_symlink_version_files() {
        use std::os::unix::fs::symlink;
        let fixture=Fixture::new();
        let history=fixture.service();
        let note=fixture.vault.join("Aliased.md");
        let text="external history snapshot";
        fixture.save(&history,&note,text,Source::External);
        let id=history.page(&||fixture.roots(),&note,0,1)
            .versions[0].id.clone();
        let dir=fixture.history_of("Aliased.md");
        let version=dir.join(&id);
        let hash=blake3::hash(text.as_bytes()).to_hex().to_string();
        let extra=dir.join("hardlinked-other-name");
        fs::hard_link(&version,&extra).unwrap();
        assert!(history.inspect_cold_external_version(
            &||fixture.roots(),&note,&id,&hash,text.len() as u64,
        ).is_err());
        fs::remove_file(&extra).unwrap();
        fs::remove_file(&version).unwrap();
        let external=fixture.vault.join("External.md");
        fs::write(&external,text).unwrap();
        symlink(&external,&version).unwrap();
        assert!(history.inspect_cold_external_version(
            &||fixture.roots(),&note,&id,&hash,text.len() as u64,
        ).is_err());
    }

    #[test]
    fn p0g3b_strict_history_proof_identifies_new_version_under_history_lock() {
        use super::HistorySaveEffect;
        let fixture = Fixture::new();
        let history = fixture.service();
        let note = fixture.vault.join("BoundHistory.md");
        let original = "protected old revision";
        let updated = "fresh external S3 candidate for strict history proof";
        fs::write(&note, updated).unwrap();
        let new_hash = blake3::hash(updated.as_bytes()).to_hex().to_string();
        let outcome = history.try_saved_impl(
            &|| fixture.roots(), &note,
            NoteWrite {
                disk_before: Some((
                    original.to_owned(), std::time::SystemTime::now(),
                )),
                text: updated, hash: &new_hash,
                source: Source::External, name: Some("candidate"),
            }, true, true,
        ).expect("one current snapshot must be proven");
        let id = match &outcome.effect {
            HistorySaveEffect::Created(id) => id.clone(),
            unexpected => panic!("expected new snapshot: {unexpected:?}"),
        };
        let proof = outcome.verified_version.as_ref().unwrap();
        assert_eq!(proof.version_id, id);
        assert_eq!(proof.content_hash, new_hash);
        assert_eq!(proof.content_length, updated.len());
        assert_eq!(fs::read(fixture.history_of("BoundHistory.md").join(&id))
            .unwrap(), updated.as_bytes());
        assert!(outcome.changed());
    }

    #[test]
    fn p0g3b_strict_history_rejects_local_source_before_creating_version() {
        let fixture = Fixture::new();
        let history = fixture.service();
        let note = fixture.vault.join("LocallyMutable.md");
        let text = "local typed revision would be coalescible";
        fs::write(&note, text).unwrap();
        let hash = blake3::hash(text.as_bytes()).to_hex().to_string();
        // This would normally be CreateNew; the strict, non-authorizing S3
        // proof may only observe an external save. The regular editor still
        // retains its existing local coalescing path.
        let result = history.try_saved_impl(
            &|| fixture.roots(), &note,
            write(text, Source::Me, &hash, None), true, true,
        );
        assert!(result.is_err(), "Source::Me would permit later coalescing");
        assert!(versions(&fixture.history_of("LocallyMutable.md")).is_empty());
        assert!(history.try_saved(
            &|| fixture.roots(), &note,
            write(text, Source::Me, &hash, None),
        ).unwrap(), "ordinary local save remains supported");
    }

    #[test]
    fn p0g3b_history_observation_is_not_permanent_archive() {
        let fixture = Fixture::new();
        let history = fixture.service();
        let note = fixture.vault.join("ExternalObservation.md");
        let text = "external revision verified once";
        fs::write(&note, text).unwrap();
        let hash = blake3::hash(text.as_bytes()).to_hex().to_string();
        let result = history.try_saved_impl(
            &|| fixture.roots(), &note,
            write(text, Source::External, &hash, None), true, true,
        ).expect("strictly create history version");
        let proof = result.verified_version.expect("observed exact version");
        let dir = fixture.history_of("ExternalObservation.md");
        assert_eq!(proof.content_hash, hash);
        // A same-UID writer can mutate even a once-verified version after the
        // history lock is released. A future native receipt MUST retain its
        // own protected bytes and independently recheck before remote ACK.
        fs::write(dir.join(&proof.version_id), b"changed after receipt").unwrap();
        assert!(super::HistoryService::verify_history_version(
            &dir, &proof.version_id, text, &hash,
        ).is_err(), "later history mutation invalidates the old observation");
    }

    #[test]
    fn p0g3b_strict_history_proof_refuses_skip_and_label_only() {
        let fixture = Fixture::new();
        let history = fixture.service();
        let note = fixture.vault.join("SameContent.md");
        let text = "already saved";
        fs::write(&note, text).unwrap();
        let hash = blake3::hash(text.as_bytes()).to_hex().to_string();
        assert!(history.try_saved(
            &|| fixture.roots(), &note, write(text, Source::External, &hash, None),
        ).unwrap());
        // Normal legacy saves preserve their existing quiet/skip result.
        assert!(!history.try_saved(
            &|| fixture.roots(), &note, write(text, Source::External, &hash, None),
        ).unwrap());
        let strict = history.try_saved_impl(
            &|| fixture.roots(), &note,
            write(text, Source::External, &hash, None), true, true,
        );
        assert!(strict.is_err(), "Skip has no unique snapshot commit receipt");
        let label_only = history.try_saved_impl(
            &|| fixture.roots(), &note,
            write(text, Source::External, &hash, Some("label only")), true, true,
        );
        assert!(label_only.is_err(), "A label is not a content-version receipt");
        assert_eq!(versions(&fixture.history_of("SameContent.md")).len(), 1);
        assert!(crate::history::store::names(
            &fixture.history_of("SameContent.md")
        ).is_empty(), "strict refusal must happen before writing a label");
    }

    #[test]
    fn p0g3b_strict_history_proof_refuses_coalesced_update() {
        let fixture = Fixture::new();
        let history = fixture.service();
        let note = fixture.vault.join("Coalesced.md");
        let original = "first local edit";
        let revised = "first local edit, amended immediately";
        fs::write(&note, original).unwrap();
        let first_hash = blake3::hash(original.as_bytes()).to_hex().to_string();
        assert!(history.try_saved(
            &|| fixture.roots(), &note,
            write(original, Source::Me, &first_hash, None),
        ).unwrap());
        fs::write(&note, revised).unwrap();
        let second_hash = blake3::hash(revised.as_bytes()).to_hex().to_string();
        let result = history.try_saved_impl(
            &|| fixture.roots(), &note,
            write(revised, Source::Me, &second_hash, None), true, true,
        );
        assert!(result.is_err(),
            "a mutable/coalesced version cannot prove immutable history identity");
        let stored = versions(&fixture.history_of("Coalesced.md"));
        assert_eq!(stored.len(), 1,
            "normal history coalescing is preserved even when strict evidence is refused");
        assert_eq!(fs::read_to_string(
            fixture.history_of("Coalesced.md").join(&stored[0].id),
        ).unwrap(), original,
            "strict refusal must precede any mutation of the old snapshot");
        // The normal editor remains allowed to coalesce later, without using
        // the strict receipt-only path or breaking its old milestone rules.
        assert!(history.try_saved(
            &|| fixture.roots(), &note,
            write(revised, Source::Me, &second_hash, None),
        ).unwrap());
        assert_eq!(versions(&fixture.history_of("Coalesced.md")).len(), 1);
        assert_eq!(fs::read_to_string(
            fixture.history_of("Coalesced.md").join(&stored[0].id),
        ).unwrap(), revised);
    }

    #[test]
    fn p0g3b_strict_history_proof_never_deletes_reverted_version() {
        let fixture = Fixture::new();
        let history = fixture.service();
        let note = fixture.vault.join("Revert.md");
        let earlier = "first history text";
        let later = "second history text";
        fs::write(&note, earlier).unwrap();
        let first_hash = blake3::hash(earlier.as_bytes()).to_hex().to_string();
        assert!(history.try_saved(
            &|| fixture.roots(), &note,
            write(earlier, Source::External, &first_hash, None),
        ).unwrap());
        fs::write(&note, later).unwrap();
        let second_hash = blake3::hash(later.as_bytes()).to_hex().to_string();
        assert!(history.try_saved(
            &|| fixture.roots(), &note,
            write(later, Source::Me, &second_hash, None),
        ).unwrap());
        let dir = fixture.history_of("Revert.md");
        let saved = versions(&dir);
        assert_eq!(saved.len(), 2);
        let result = history.try_saved_impl(
            &|| fixture.roots(), &note,
            write(earlier, Source::Me, &first_hash, None), true, true,
        );
        assert!(result.is_err(), "reversion is not an immutable new snapshot");
        let after = versions(&dir);
        assert_eq!(after.len(), 2, "strict rejection must not delete a version");
        assert_eq!(after[1].id, saved[1].id);
        assert_eq!(fs::read_to_string(dir.join(&saved[1].id)).unwrap(), later);
    }

    #[test]
    fn p0g3b_strict_history_proof_refuses_forged_expected_hash_after_write() {
        let fixture = Fixture::new();
        let history = fixture.service();
        let note = fixture.vault.join("TamperedDigest.md");
        let text = "trusted bytes in local history";
        fs::write(&note, text).unwrap();
        let forged_hash = "a".repeat(64);
        let result = history.try_saved_impl(
            &|| fixture.roots(), &note,
            write(text, Source::External, &forged_hash, None), true, true,
        );
        assert!(result.is_err(), "a wrong digest must never attest a snapshot");
        assert!(versions(&fixture.history_of("TamperedDigest.md")).len() > 0,
            "bytes may already be durable: refusal must be inspection-only");
        // The method does not return a verified version on uncertain write.
    }

    #[test]
    fn a_note_outside_known_workspaces_has_no_history() {
        let fixture = Fixture::new();
        let history = fixture.service();
        let stray = fixture.data.join("Чужая.md");
        fs::create_dir_all(&fixture.data).unwrap();
        fs::write(&stray, "текст").unwrap();

        history.saved(&|| fixture.roots(), &stray, write("текст!", Source::Agent, "hash", None));

        assert!(!fixture.vault.join(".aquilum").exists());
        assert!(!fixture.data.join(".aquilum").exists());
    }

    #[test]
    fn the_device_id_is_kept_between_launches() {
        let fixture = Fixture::new();
        let first = fixture.service();
        let second = fixture.service();
        assert_eq!(first.device, second.device);
        assert_eq!(first.device.len(), 8);
    }

    #[cfg(feature = "sync-s3")]
    #[test]
    fn enrollment_waits_for_history_files_and_late_mutations_observe_hold() {
        use super::PROCESS_HISTORY_FILES;
        use crate::files::error::FileCommandError;
        use std::sync::{mpsc, Arc};
        use std::sync::atomic::{AtomicBool, Ordering};
        use std::thread;
        use std::time::Duration;

        let fixture = Fixture::new();
        let history = Arc::new(fixture.service());
        let policy = Arc::new(AtomicBool::new(false));
        history.bind_guarded_participant_policy(Arc::clone(&policy));

        // A history operation that was already admitted owns the shared
        // mutex. The enrolling Core MUST wait for that operation to finish
        // before switching the live participant flag and exposing new routes.
        let held_history = PROCESS_HISTORY_FILES.lock().unwrap();
        let (ready_tx, ready_rx) = mpsc::channel();
        let (done_tx, done_rx) = mpsc::channel();
        let worker_service = Arc::clone(&history);
        let worker_policy = Arc::clone(&policy);
        let worker = thread::spawn(move || {
            ready_tx.send(()).unwrap();
            let result = worker_service.with_participant_enrollment_fence(|| {
                worker_policy.store(true, Ordering::Release);
                Ok::<(), FileCommandError>(())
            });
            done_tx.send(result).unwrap();
        });
        ready_rx.recv_timeout(Duration::from_secs(10)).unwrap();
        assert!(matches!(
            done_rx.recv_timeout(Duration::from_millis(100)),
            Err(mpsc::RecvTimeoutError::Timeout)
        ), "participant switched while a history writer still held the mutex");
        assert!(!policy.load(Ordering::Acquire));
        drop(held_history);
        done_rx.recv_timeout(Duration::from_secs(20)).unwrap().unwrap();
        worker.join().unwrap();
        assert!(policy.load(Ordering::Acquire));

        let note = fixture.vault.join("NoNewHistory.md");
        fs::write(&note, "unmodified").unwrap();
        let blocked = history.try_saved(
            &|| fixture.roots(), &note,
            NoteWrite {
                disk_before: None,
                text: "rejected",
                hash: "never-publish",
                source: Source::Agent,
                name: None,
            },
        );
        assert!(blocked.is_err());
        assert!(!fixture.history_of("NoNewHistory.md").exists());
        assert_eq!(fs::read_to_string(&note).unwrap(), "unmodified");
    }
