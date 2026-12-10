    use super::*;
    use tempfile::tempdir;

    #[test]
    fn two_host_issued_agents_are_distinct_and_no_secret_is_saved() {
        let dir = tempdir().unwrap();
        let path = dir.path().join("agent-credentials.sqlite3");
        let mut store = AgentCredentialStore::open(&path).unwrap();
        let mut alice = store.issue_principal("Agent A", None).unwrap();
        let mut bob = store.issue_principal("Agent B", None).unwrap();
        let alice_token = alice.take_bearer_once().unwrap();
        let bob_token = bob.take_bearer_once().unwrap();
        assert!(alice.take_bearer_once().is_none());
        assert!(bob.take_bearer_once().is_none());
        assert_ne!(alice.principal, bob.principal);
        assert_ne!(alice.credential, bob.credential);
        assert_ne!(alice_token.as_str(), bob_token.as_str());
        assert_eq!(store.authenticate(alice_token.as_str()).unwrap().principal, alice.principal);
        assert_eq!(store.authenticate(bob_token.as_str()).unwrap().principal, bob.principal);
        let forged = format!(
            "{TOKEN_PREFIX}.{}.{}",
            bob.credential.0,
            alice_token.as_str().split('.').next_back().unwrap()
        );
        assert_eq!(store.authenticate(&forged), Err(AgentCredentialError::Denied));
        let secret = alice_token.as_str().as_bytes().to_vec();
        drop(store);
        let disk = std::fs::read(&path).unwrap();
        assert!(!disk.windows(secret.len()).any(|window| window == secret));
    }

    #[test]
    fn revoke_is_durable_and_unknown_bearers_fail_closed() {
        let dir = tempdir().unwrap();
        let path = dir.path().join("agents.sqlite3");
        let mut store = AgentCredentialStore::open(&path).unwrap();
        let mut issued = store.issue_principal("Reader", None).unwrap();
        let token = issued.take_bearer_once().unwrap();
        let old_epoch = store.authenticate(token.as_str()).unwrap().epoch;
        let new_epoch = store.revoke(issued.credential).unwrap();
        assert!(new_epoch > old_epoch);
        assert_eq!(store.authenticate(token.as_str()), Err(AgentCredentialError::Denied));
        assert_eq!(store.authenticate("akmcp1.broken"), Err(AgentCredentialError::Denied));
        assert_eq!(store.revoke(issued.credential), Err(AgentCredentialError::Denied));
        drop(store);
        let reopened = AgentCredentialStore::open(&path).unwrap();
        assert_eq!(reopened.authenticate(token.as_str()), Err(AgentCredentialError::Denied));
    }

    #[test]
    fn independent_process_connections_cannot_both_revoke_and_rotate() {
        use std::sync::{Arc, Barrier};
        use std::thread;

        let dir = tempdir().unwrap();
        let path = dir.path().join("agents.sqlite3");
        let mut host = AgentCredentialStore::open(&path).unwrap();
        let mut issued = host.issue_principal("Concurrent agent", None).unwrap();
        let old_token = issued.take_bearer_once().unwrap();
        let id = issued.credential;
        drop(host);

        let start = Arc::new(Barrier::new(3));
        let revoke_path = path.clone();
        let revoke_barrier = Arc::clone(&start);
        let revoker = thread::spawn(move || {
            let mut store = AgentCredentialStore::open(&revoke_path).unwrap();
            revoke_barrier.wait();
            store.revoke(id)
        });
        let rotate_path = path.clone();
        let rotate_barrier = Arc::clone(&start);
        let rotator = thread::spawn(move || {
            let mut store = AgentCredentialStore::open(&rotate_path).unwrap();
            rotate_barrier.wait();
            store.rotate(id, None)
        });
        start.wait();
        let revoked = revoker.join().unwrap();
        let rotated = rotator.join().unwrap();
        assert_ne!(revoked.is_ok(), rotated.is_ok(), "exactly one transaction must win");
        assert_eq!(
            revoked.as_ref().err().or(rotated.as_ref().err()),
            Some(&AgentCredentialError::Denied)
        );

        let reopened = AgentCredentialStore::open(&path).unwrap();
        assert_eq!(reopened.authenticate(old_token.as_str()), Err(AgentCredentialError::Denied));
        if let Ok(mut new_key) = rotated {
            let new_token = new_key.take_bearer_once().unwrap();
            assert_eq!(
                reopened.authenticate(new_token.as_str()).unwrap().principal,
                new_key.principal
            );
        }
    }

    #[test]
    fn rotate_invalidates_old_bearer_and_increments_epoch_once() {
        let dir = tempdir().unwrap();
        let path = dir.path().join("agents.sqlite3");
        let mut store = AgentCredentialStore::open(&path).unwrap();
        let mut first = store.issue_principal("Indexer", None).unwrap();
        let original = first.take_bearer_once().unwrap();
        let mut next = store.rotate(first.credential, None).unwrap();
        let next_token = next.take_bearer_once().unwrap();
        assert_eq!(first.principal, next.principal);
        assert_eq!(next.epoch, first.epoch + 1);
        assert_eq!(store.authenticate(original.as_str()), Err(AgentCredentialError::Denied));
        assert_eq!(store.authenticate(next_token.as_str()).unwrap().epoch, next.epoch);
        drop(store);
        let reopened = AgentCredentialStore::open(&path).unwrap();
        assert_eq!(reopened.authenticate(original.as_str()), Err(AgentCredentialError::Denied));
        assert!(reopened.authenticate(next_token.as_str()).is_ok());
    }

    #[test]
    fn disabled_principal_stays_denied_after_reopen() {
        let dir = tempdir().unwrap();
        let path = dir.path().join("agents.sqlite3");
        let mut store = AgentCredentialStore::open(&path).unwrap();
        let mut issued = store.issue_principal("Job runner", None).unwrap();
        let token = issued.take_bearer_once().unwrap();
        let epoch = store.disable_principal(issued.principal).unwrap();
        assert!(epoch > issued.epoch);
        assert_eq!(store.authenticate(token.as_str()), Err(AgentCredentialError::Denied));
        assert_eq!(store.rotate(issued.credential, None).err(), Some(AgentCredentialError::Denied));
        drop(store);
        let reopened = AgentCredentialStore::open(&path).unwrap();
        assert_eq!(reopened.authenticate(token.as_str()), Err(AgentCredentialError::Denied));
    }

    #[test]
    fn expiry_tamper_and_invalid_labels_fail_closed() {
        let dir = tempdir().unwrap();
        let path = dir.path().join("agents.sqlite3");
        let mut store = AgentCredentialStore::open(&path).unwrap();
        assert_eq!(store.issue_principal("", None).err(), Some(AgentCredentialError::InvalidLabel));
        assert_eq!(
            store.issue_principal("agent", Some(1)).err(),
            Some(AgentCredentialError::InvalidExpiry)
        );
        let mut issued = store.issue_principal("Temporary", None).unwrap();
        let token = issued.take_bearer_once().unwrap();
        store.db.execute(
            "UPDATE agent_credentials SET expires_at=1 WHERE id=?1",
            [issued.credential.0.to_string()],
        ).unwrap();
        assert_eq!(store.authenticate(token.as_str()), Err(AgentCredentialError::Denied));
    }

    #[test]
    fn arbitrary_existing_database_and_wrong_schema_are_rejected() {
        let dir = tempdir().unwrap();
        let path = dir.path().join("intruder.sqlite3");
        let db = Connection::open(&path).unwrap();
        db.execute_batch("CREATE TABLE unrelated (id TEXT);").unwrap();
        drop(db);
        assert!(matches!(AgentCredentialStore::open(&path), Err(AgentCredentialError::CorruptStore)));

        let fresh = dir.path().join("unsupported.sqlite3");
        let store = AgentCredentialStore::open(&fresh).unwrap();
        drop(store);
        let db = Connection::open(&fresh).unwrap();
        db.execute_batch("PRAGMA user_version=99;").unwrap();
        drop(db);
        assert!(matches!(
            AgentCredentialStore::open(&fresh),
            Err(AgentCredentialError::UnsupportedSchema)
        ));
    }
