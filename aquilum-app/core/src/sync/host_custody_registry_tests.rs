    use super::*;
    use std::fs;
    use tempfile::TempDir;

    fn specimen() -> (TempDir, std::path::PathBuf, std::path::PathBuf,
                       std::path::PathBuf, HostCustodyRecord) {
        let temp = tempfile::tempdir().unwrap();
        let host = temp.path().join("shared-host");
        let vault = temp.path().join("vault");
        let appdata = temp.path().join("appdata-a");
        let scope = temp.path().join("external-OS-lock-scope");
        for dir in [&host, &vault, &appdata, &scope] { fs::create_dir(dir).unwrap(); }
        let database = host.join("approved.sqlite");
        let record = HostCustodyRecord {
            root_path: fs::canonicalize(&vault).unwrap().to_string_lossy().into_owned(),
            root_identity: PhysicalObjectId { device: 1001, file: 9001 },
            vault_id: VaultId::new(),
            profile_id: "approved-s3".into(),
            custody_scope_path: fs::canonicalize(scope).unwrap().to_string_lossy().into_owned(),
            lock_identity: PhysicalObjectId { device: 1001, file: 2209 },
        };
        (temp, database, vault, appdata, record)
    }

    // Only successful baseline setup is shared; each test retains its own
    // admission, tampering, mutation and denial assertions.
    fn provision_enrolled_fixture(
        db: &Path, vault: &Path, appdata: &Path, record: &HostCustodyRecord,
    ) -> SharedHostCustodyRegistry {
        let mut registry = SharedHostCustodyRegistry::provision_new(
            db, &[vault, appdata],
        ).unwrap();
        registry.enroll(record).unwrap();
        registry
    }

    /// Negative trust falsifier for MCP and replica grants: a second
    /// user-provisioned valid host ledger can contain exactly the same durable
    /// enrollment as the alleged installer ledger. Even successful
    /// inspect()/root/profile/lock matches are NOT an issuer proof.
    #[test]
    fn copied_valid_host_ledger_is_not_installer_authorization() {
        let (temp, db, vault, appdata, record) = specimen();
        let mut original = SharedHostCustodyRegistry::provision_new(
            &db, &[vault.as_path(), appdata.as_path()],
        ).unwrap();
        original.enroll(&record).unwrap();

        let untrusted_host = temp.path().join("same-user-forged-host");
        fs::create_dir(&untrusted_host).unwrap();
        let untrusted_db = untrusted_host.join("approved.sqlite");
        let mut counterfeit = SharedHostCustodyRegistry::provision_new(
            &untrusted_db, &[vault.as_path(), appdata.as_path()],
        ).unwrap();
        counterfeit.enroll(&record).unwrap();

        // Both databases are well-formed and pass the same lookup, including
        // the physical-root, remote VaultId, profile and OS lock identities.
        let actual = original.inspect(
            Path::new(&record.root_path), record.root_identity,
        ).unwrap();
        let forged = counterfeit.inspect(
            Path::new(&record.root_path), record.root_identity,
        ).unwrap();
        assert_eq!(actual, Some(record.clone()));
        assert_eq!(forged, actual);
        drop(counterfeit);

        // Cold-open is not external attestation: both identical records
        // remain readable after reopening the forged same-user ledger.
        let reopened = SharedHostCustodyRegistry::open_existing(&untrusted_db)
            .unwrap();
        assert_eq!(
            reopened.inspect(Path::new(&record.root_path), record.root_identity)
                .unwrap(),
            Some(record),
        );
        // No MCP grant or privileged broker ticket is ever created here.
    }

    #[test]
    fn missing_install_refuses_and_does_not_create_database() {
        let (_temp, db, _vault, _app, _) = specimen();
        assert!(SharedHostCustodyRegistry::open_existing(&db).is_err());
        assert!(!db.exists());
    }

    #[test]
    fn host_install_is_outside_private_appdata_and_never_reinitializes() {
        let (_temp, db, vault, appdata, _) = specimen();
        assert!(SharedHostCustodyRegistry::provision_new(
            &appdata.join("wrong.sqlite"), &[vault.as_path(), appdata.as_path()],
        ).is_err());
        assert!(!appdata.join("wrong.sqlite").exists());
        let _owner = SharedHostCustodyRegistry::provision_new(
            &db, &[vault.as_path(), appdata.as_path()],
        ).unwrap();
        assert!(SharedHostCustodyRegistry::provision_new(
            &db, &[vault.as_path(), appdata.as_path()],
        ).is_err());
    }

    #[test]
    fn separate_appdata_reader_observes_enrollment_after_cold_reopen() {
        let (_temp, db, vault, appdata, record) = specimen();
        let mut owner = SharedHostCustodyRegistry::provision_new(
            &db, &[vault.as_path(), appdata.as_path()],
        ).unwrap();
        owner.enroll(&record).unwrap();
        owner.enroll(&record).unwrap();
        drop(owner);
        // Represents another independently opened Core/appdata: the key is
        // the physical root+shared host DB, not A's local workspace UUID.
        let reader = SharedHostCustodyRegistry::open_existing(&db).unwrap();
        assert_eq!(reader.inspect(Path::new(&record.root_path), record.root_identity)
            .unwrap(), Some(record));
    }

    /// Real separate OS process: no private appdata is consulted when
    /// reopening the installer-owned shared ledger. This only proves shared
    /// registry reachability, not an enrolled File Gate writer refusal.
    #[test]
    fn host_custody_process_child_entrypoint() {
        let Some(db) = std::env::var_os("AKULA_HOST_CUSTODY_CHILD_DB") else {
            return;
        };
        let root = std::env::var_os("AKULA_HOST_CUSTODY_CHILD_ROOT").unwrap();
        if let Some(json) = std::env::var_os("AKULA_HOST_CUSTODY_CHILD_ENROLL_JSON") {
            let record: HostCustodyRecord =
                serde_json::from_str(&json.to_string_lossy()).unwrap();
            let report = std::path::PathBuf::from(
                std::env::var_os("AKULA_HOST_CUSTODY_CHILD_ENROLL_REPORT").unwrap()
            );
            let mut registry = SharedHostCustodyRegistry::open_existing(Path::new(&db)).unwrap();
            assert_eq!(fs::canonicalize(Path::new(&root)).unwrap().to_str().unwrap(),
                record.root_path);
            fs::write(report.with_extension("ready"), b"ready").unwrap();
            registry.enroll(&record).unwrap();
            fs::write(&report, b"enrolled").unwrap();
            return;
        }
        let registry = SharedHostCustodyRegistry::open_existing(Path::new(&db)).unwrap();
        let value = registry.inspect(
            Path::new(&root),
            PhysicalObjectId { device: 1001, file: 9001 },
        ).unwrap().expect("second process cannot lose host registration");
        assert_eq!(value.profile_id, "approved-s3");
        assert!(value.lock_identity.valid());
    }

    #[test]
    fn actual_separate_process_reopens_shared_enrollment() {
        const CHILD: &str =
            "sync::host_custody_registry::tests::host_custody_process_child_entrypoint";
        let (_temp, db, vault, appdata, record) = specimen();
        let owner = provision_enrolled_fixture(&db, &vault, &appdata, &record);
        drop(owner);
        let output = std::process::Command::new(std::env::current_exe().unwrap())
            .arg("--exact")
            .arg(CHILD)
            .arg("--nocapture")
            .env("AKULA_HOST_CUSTODY_CHILD_DB", &db)
            .env("AKULA_HOST_CUSTODY_CHILD_ROOT", &record.root_path)
            .output()
            .unwrap();
        assert!(output.status.success(),
            "real child failed to reopen shared ledger: stdout={}, stderr={}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr));
        assert!(String::from_utf8_lossy(&output.stdout).contains(
            "host_custody_process_child_entrypoint ... ok"
        ), "child did not actually run the expected test: {:?}", output.status);
    }

    /// Real child OS process and one installer-owned SQLite writer epoch:
    /// ordinary primary+history finishes before another process can enroll
    /// this physical root. Enrollment subsequently forbids the operation.
    /// The ordinary Core entrypoint does not yet acquire this lease itself.
    #[test]
    fn cross_process_enrollment_waits_for_host_epoch_and_denies_later_write() {
        use crate::app_core::{Core, CoreEvent};
        use crate::files::gate;
        use crate::history::Source;
        use crate::sync::filegate_lock_probe::PinnedProbeRoot;
        use std::cell::Cell;
        use std::process::Command;
        use std::sync::Arc;
        use std::thread;
        use std::time::{Duration, Instant};

        const CHILD: &str =
            "sync::host_custody_registry::tests::host_custody_process_child_entrypoint";
        let (temp, db, vault, appdata, mut record) = specimen();
        let observed = PinnedProbeRoot::open(&vault).unwrap().identity();
        record.root_identity = PhysicalObjectId {
            device: observed.0, file: observed.1,
        };
        let mut host = SharedHostCustodyRegistry::provision_new(
            &db, &[vault.as_path(), appdata.as_path()],
        ).unwrap();
        let core_b = Core::open(&appdata, Arc::new(|_: CoreEvent| {}));
        core_b.ui_state.resolve_workspace(vault.to_str().unwrap(), 1).unwrap();
        let target = vault.join("PriorOrdinary.md");
        let report = temp.path().join("enrollment-finished.txt");

        let mut child = host.with_unenrolled_epoch(&vault, record.root_identity, || {
            let child = Command::new(std::env::current_exe().unwrap())
                .arg("--exact").arg(CHILD).arg("--nocapture")
                .env("AKULA_HOST_CUSTODY_CHILD_DB", &db)
                .env("AKULA_HOST_CUSTODY_CHILD_ROOT", &record.root_path)
                .env("AKULA_HOST_CUSTODY_CHILD_ENROLL_JSON",
                     serde_json::to_string(&record).unwrap())
                .env("AKULA_HOST_CUSTODY_CHILD_ENROLL_REPORT", &report)
                .spawn().unwrap();
            let start = Instant::now();
            while !report.with_extension("ready").exists() {
                assert!(start.elapsed() < Duration::from_secs(15),
                    "separate enrollment process failed to start");
                thread::sleep(Duration::from_millis(10));
            }
            thread::sleep(Duration::from_millis(180));
            assert!(!report.exists(),
                "enrollment committed while ordinary primary/history held host epoch");
            gate::create(&core_b, &target, "prior content", Source::Me, None)
                .unwrap();
            child
        }).unwrap();
        assert!(child.wait().unwrap().success());
        assert_eq!(fs::read_to_string(&report).unwrap(), "enrolled");

        let attempted = Cell::new(false);
        assert!(matches!(
            host.with_unenrolled_epoch(&vault, record.root_identity, || {
                attempted.set(true);
                gate::write(&core_b, &target, "forbidden after enrollment",
                    None, Source::Me, None)
            }),
            Err(HostCustodyError::ConflictingEnrollment)
        ));
        assert!(!attempted.get(), "epoch ran a mutation after enrollment");
        assert_eq!(fs::read_to_string(&target).unwrap(), "prior content");
        assert_eq!(host.inspect(&vault, record.root_identity).unwrap(), Some(record));
    }

    #[test]
    fn enrollment_refuses_nested_roots_in_either_order_but_allows_siblings() {
        let (temp, db, vault, appdata, parent) = specimen();
        let nested = vault.join("second-appdata-nested");
        let sibling = temp.path().join("unrelated-root");
        fs::create_dir(&nested).unwrap();
        fs::create_dir(&sibling).unwrap();
        let mut nested_record = parent.clone();
        nested_record.root_path =
            fs::canonicalize(&nested).unwrap().to_string_lossy().into_owned();
        nested_record.root_identity.file += 1;
        nested_record.vault_id = VaultId::new();

        let mut sibling_record = parent.clone();
        sibling_record.root_path =
            fs::canonicalize(&sibling).unwrap().to_string_lossy().into_owned();
        sibling_record.root_identity.file += 2;
        sibling_record.vault_id = VaultId::new();

        let mut host = SharedHostCustodyRegistry::provision_new(
            &db, &[vault.as_path(), appdata.as_path()],
        ).unwrap();
        host.enroll(&parent).unwrap();
        assert!(matches!(host.enroll(&nested_record),
            Err(HostCustodyError::ConflictingEnrollment)));
        // A rejected nested insert must not poison the transaction or
        // prohibit a genuinely distinct physical workspace.
        host.enroll(&sibling_record).unwrap();
        assert_eq!(host.inspect(Path::new(&sibling_record.root_path),
            sibling_record.root_identity).unwrap(), Some(sibling_record));
        assert_eq!(host.inspect(Path::new(&parent.root_path),
            parent.root_identity).unwrap(), Some(parent.clone()));
        drop(host);

        // Reverse the order in a separate installer-provisioned database.
        let reverse_db = db.with_file_name("reverse.sqlite");
        let mut host = SharedHostCustodyRegistry::provision_new(
            &reverse_db, &[vault.as_path(), appdata.as_path()],
        ).unwrap();
        host.enroll(&nested_record).unwrap();
        assert!(matches!(host.enroll(&parent),
            Err(HostCustodyError::ConflictingEnrollment)));
        assert_eq!(host.inspect(Path::new(&nested_record.root_path),
            nested_record.root_identity).unwrap(), Some(nested_record));
    }

    #[test]
    fn nested_workspaces_cannot_evade_an_enrolled_parent_under_host_epoch() {
        let (_temp, db, vault, appdata, record) = specimen();
        let child = vault.join("independent-appdata-child");
        fs::create_dir(&child).unwrap();
        let mut host = provision_enrolled_fixture(&db, &vault, &appdata, &record);
        let mut changed = false;
        let child_identity = PhysicalObjectId { device: 9000, file: 9999 };
        assert!(matches!(host.with_unenrolled_epoch(
            &child, child_identity, || { changed = true; },
        ), Err(HostCustodyError::ConflictingEnrollment)));
        assert!(!changed, "nested Core escaped enrolled parent");
    }

    #[test]
    fn same_path_new_physical_root_or_same_root_new_vault_is_hold() {
        let (_temp, db, vault, appdata, record) = specimen();
        let mut owner = provision_enrolled_fixture(&db, &vault, &appdata, &record);
        assert!(matches!(owner.inspect(Path::new(&record.root_path),
            PhysicalObjectId { device: 1001, file: 9002 }),
            Err(HostCustodyError::ConflictingEnrollment)));
        let mut foreign = record.clone();
        foreign.vault_id = VaultId::new();
        assert!(matches!(owner.enroll(&foreign),
            Err(HostCustodyError::ConflictingEnrollment)));
        let mut moved = record;
        // Keep a valid absolute path on Windows as well as Unix; a Unix-only
        // slash path is not a valid Windows absolute enrollment candidate.
        moved.root_path = Path::new(&moved.root_path)
            .with_file_name("other-vault").to_string_lossy().into_owned();
        assert!(matches!(owner.enroll(&moved),
            Err(HostCustodyError::ConflictingEnrollment)));
    }

    #[test]
    fn real_physical_root_replacement_refuses_an_unchanged_path() {
        use crate::sync::filegate_lock_probe::PinnedProbeRoot;
        let (temp, db, vault, appdata, mut record) = specimen();
        let observed = PinnedProbeRoot::open(&vault).unwrap().identity();
        record.root_identity = PhysicalObjectId {
            device: observed.0, file: observed.1,
        };
        let owner = provision_enrolled_fixture(&db, &vault, &appdata, &record);
        drop(owner);
        let old_path = temp.path().join("vault-moved-away");
        fs::rename(&vault, &old_path).unwrap();
        fs::create_dir(&vault).unwrap();
        let new_id = PinnedProbeRoot::open(&vault).unwrap().identity();
        assert_ne!(observed, new_id, "fixture must replace the physical root");
        let reopened = SharedHostCustodyRegistry::open_existing(&db).unwrap();
        assert!(matches!(reopened.inspect(
            &vault,
            PhysicalObjectId { device: new_id.0, file: new_id.1 },
        ), Err(HostCustodyError::ConflictingEnrollment)));
    }

    #[test]
    fn damaged_index_cannot_disappear_into_unregistered_state() {
        let (_temp, db, vault, appdata, record) = specimen();
        let owner = provision_enrolled_fixture(&db, &vault, &appdata, &record);
        drop(owner);
        let conn = Connection::open(&db).unwrap();
        conn.execute(
            "UPDATE shared_custody SET root_key = '0000000000009999:0000000000008888'",
            [],
        ).unwrap();
        drop(conn);
        assert!(matches!(SharedHostCustodyRegistry::open_existing(&db),
            Err(HostCustodyError::DamagedRegistry)));
    }

    #[test]
    fn tamper_checksum_missing_table_and_future_schema_fail_closed() {
        let (_temp, db, vault, appdata, record) = specimen();
        let owner = provision_enrolled_fixture(&db, &vault, &appdata, &record);
        drop(owner);
        let conn = Connection::open(&db).unwrap();
        conn.execute("UPDATE shared_custody SET record_blake3 = 'fake'", []).unwrap();
        drop(conn);
        // open_existing already walks and validates *every* durable row.
        // An invalid digest must fail at open, before inspect is possible.
        assert!(matches!(SharedHostCustodyRegistry::open_existing(&db),
            Err(HostCustodyError::DamagedRegistry)));
        let conn = Connection::open(&db).unwrap();
        conn.execute_batch("PRAGMA user_version = 9;").unwrap();
        drop(conn);
        assert!(matches!(SharedHostCustodyRegistry::open_existing(&db),
            Err(HostCustodyError::UnsupportedSchema)));
    }

    #[test]
    fn caller_spelling_must_not_hide_a_registered_physical_root() {
        let (_temp, db, vault, appdata, record) = specimen();
        let installer = provision_enrolled_fixture(&db, &vault, &appdata, &record);
        drop(installer);
        let other_core = SharedHostCustodyRegistry::open_existing(&db).unwrap();
        // Pass the uncanonicalized path used by the second Core. On Windows
        // the durable record instead carries an extended-length path.
        assert_eq!(other_core.inspect(&vault, record.root_identity).unwrap(),
            Some(record.clone()));
        let changed_id = PhysicalObjectId {
            file: record.root_identity.file + 1, ..record.root_identity
        };
        assert!(matches!(other_core.inspect(&vault, changed_id),
            Err(HostCustodyError::ConflictingEnrollment)),
            "same physical root pathname with different OS ID must HOLD");
    }

    #[cfg(unix)]
    #[test]
    fn symlink_alias_cannot_represent_same_physical_root_in_host_ledger() {
        let (temp, db, vault, appdata, record) = specimen();
        let installer = provision_enrolled_fixture(&db, &vault, &appdata, &record);
        drop(installer);
        let alias = temp.path().join("aliased-vault");
        std::os::unix::fs::symlink(&vault, &alias).unwrap();
        let reader = SharedHostCustodyRegistry::open_existing(&db).unwrap();
        assert!(matches!(reader.inspect(&alias, record.root_identity),
            Err(HostCustodyError::InvalidRecord)));
        assert_eq!(reader.inspect(&vault, record.root_identity).unwrap(), Some(record));
    }

    #[cfg(unix)]
    #[test]
    fn substituted_host_parent_symlink_cannot_select_a_private_empty_ledger() {
        let (temp, db, vault, appdata, record) = specimen();
        let installer = provision_enrolled_fixture(&db, &vault, &appdata, &record);
        drop(installer);

        let old_parent = db.parent().unwrap().to_path_buf();
        let preserved_parent = temp.path().join("preserved-host");
        fs::rename(&old_parent, &preserved_parent).unwrap();

        // An attacker places a syntactically valid, empty registry in another
        // directory and swaps the compiler-pinned parent name to a symlink.
        let private_parent = temp.path().join("private-host");
        fs::create_dir(&private_parent).unwrap();
        let private_db = private_parent.join("approved.sqlite");
        drop(SharedHostCustodyRegistry::provision_new(
            &private_db, &[vault.as_path(), appdata.as_path()],
        ).unwrap());
        std::os::unix::fs::symlink(&private_parent, &old_parent).unwrap();

        assert!(matches!(
            SharedHostCustodyRegistry::open_existing(&db),
            Err(HostCustodyError::InvalidHostLocation),
        ), "parent symlink must HOLD instead of reading an empty foreign ledger");

        // Prove enrollment was not erased, migrated or reset by the refusal.
        let preserved_db = preserved_parent.join("approved.sqlite");
        let original = SharedHostCustodyRegistry::open_existing(&preserved_db).unwrap();
        assert_eq!(original.inspect(&vault, record.root_identity).unwrap(), Some(record));
    }

    #[test]
    fn missing_shared_table_does_not_rebootstrap_a_schema_one_registry() {
        let (_temp, db, vault, appdata, _) = specimen();
        let installer = SharedHostCustodyRegistry::provision_new(
            &db, &[vault.as_path(), appdata.as_path()],
        ).unwrap();
        drop(installer);
        let conn = Connection::open(&db).unwrap();
        conn.execute_batch("DROP TABLE shared_custody; PRAGMA user_version = 1;").unwrap();
        drop(conn);
        assert!(SharedHostCustodyRegistry::open_existing(&db).is_err());
        assert!(db.exists(), "broken host ledger must never be silently removed");
    }

    #[test]
    fn host_database_hardlink_is_never_a_second_ledger_identity() {
        let (temp, db, vault, appdata, record) = specimen();
        let owner = SharedHostCustodyRegistry::provision_new(
            &db, &[vault.as_path(), appdata.as_path()],
        ).unwrap();
        let alias = temp.path().join("forged-hardlink.sqlite");
        fs::hard_link(&db, &alias).unwrap();

        // Even an already open Core must stop before an unenrolled admission.
        assert!(matches!(
            owner.inspect(&vault, record.root_identity),
            Err(HostCustodyError::InvalidHostLocation),
        ));
        assert!(matches!(
            SharedHostCustodyRegistry::open_existing(&alias),
            Err(HostCustodyError::InvalidHostLocation),
        ));
        fs::remove_file(alias).unwrap();
        assert_eq!(owner.inspect(&vault, record.root_identity).unwrap(), None);
    }

    #[cfg(unix)]
    #[test]
    fn symlinked_wal_or_shm_never_becomes_an_installer_host_member() {
        let (temp, db, vault, appdata, record) = specimen();
        let owner = provision_enrolled_fixture(&db, &vault, &appdata, &record);
        drop(owner);
        let other = temp.path().join("external-fake-journal");
        fs::write(&other, b"untrusted journal bytes").unwrap();

        for suffix in ["-wal", "-shm"] {
            let mut filename = db.as_os_str().to_os_string();
            filename.push(suffix);
            let sidecar = std::path::PathBuf::from(filename);
            assert!(!sidecar.exists(),
                "the fixture must first close/flush all real SQLite sidecars");
            std::os::unix::fs::symlink(&other, &sidecar).unwrap();
            assert!(matches!(
                SharedHostCustodyRegistry::open_existing(&db),
                Err(HostCustodyError::InvalidHostLocation),
            ), "aliased {suffix} must HOLD before SQLite opens");
            fs::remove_file(sidecar).unwrap();
        }
        assert_eq!(fs::read(&other).unwrap(), b"untrusted journal bytes");
        let reopened = SharedHostCustodyRegistry::open_existing(&db).unwrap();
        assert_eq!(reopened.inspect(&vault, record.root_identity).unwrap(), Some(record));
    }

    #[cfg(unix)]
    #[test]
    fn in_flight_host_database_name_swap_refuses_epoch_before_commit() {
        use std::cell::Cell;
        use crate::sync::filegate_lock_probe::PinnedProbeRoot;

        let (temp, db, vault, appdata, _) = specimen();
        let mut owner = SharedHostCustodyRegistry::provision_new(
            &db, &[vault.as_path(), appdata.as_path()],
        ).unwrap();
        let alt = temp.path().join("another-valid-empty.sqlite");
        drop(SharedHostCustodyRegistry::provision_new(
            &alt, &[vault.as_path(), appdata.as_path()],
        ).unwrap());
        let moved = temp.path().join("old-ledger-kept.sqlite");
        let (device, file) = PinnedProbeRoot::open(&vault).unwrap().identity();
        let reached = Cell::new(false);

        let result = owner.with_unenrolled_epoch(
            &vault, PhysicalObjectId { device, file }, || {
                reached.set(true);
                // The SQLite connection stays attached to the original
                // physical object, while its pathname points at a NEW
                // valid-but-empty registry: a split-lock hazard.
                fs::rename(&db, &moved).unwrap();
                fs::rename(&alt, &db).unwrap();
            },
        );
        assert!(reached.get(), "must exercise replacement inside live epoch");
        assert!(matches!(result, Err(HostCustodyError::InvalidHostLocation)),
            "epoch must not report success after the installer name moved");
        assert!(moved.exists(), "original ledger bytes must remain for review");
        assert!(db.exists(), "the attack fixture actually replaced the name");
    }


    // Additional real cold-start/foreign-ledger falsifiers share the registry fixture.
    include!("host_cold_identity_tests.rs");
