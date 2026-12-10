    use super::*;
    use crate::mcp::agent_principals::AgentCredentialStore;
    use tempfile::tempdir;

    fn issued(
        store: &mut AgentCredentialStore,
        label: &str,
    ) -> AuthenticatedAgent {
        let mut credential = store.issue_principal(label, None).unwrap();
        let token = credential.take_bearer_once().unwrap();
        store.authenticate(token.as_str()).unwrap()
    }

    fn registered(marker: u8) -> HostVaultRegistration {
        HostVaultRegistration::from_host_custody(VaultId::new_for_host(), [marker; 32]).unwrap()
    }

    #[test]
    fn two_agents_two_registered_vaults_cannot_cross_read() {
        let dir = tempdir().unwrap();
        let mut credentials =
            AgentCredentialStore::open(&dir.path().join("credentials.sqlite3")).unwrap();
        let a = issued(&mut credentials, "A");
        let b = issued(&mut credentials, "B");
        let x = registered(11);
        let y = registered(22);

        let mut grants =
            AgentVaultGrantStore::provision_new(&dir.path().join("grants.sqlite3")).unwrap();
        let never_enrolled = registered(33);
        assert_eq!(
            grants.grant_notes_read(
                a.principal,
                never_enrolled,
                Capability::NotesRead,
                GrantScope::WholeVault,
                0,
                None,
            ),
            Err(AgentGrantError::InvalidBinding)
        );
        grants.register_host_vault(x).unwrap();
        grants.register_host_vault(y).unwrap();
        assert_eq!(
            grants.grant_notes_read(
                a.principal, x, Capability::NotesPatch, GrantScope::WholeVault, 0, None
            ),
            Err(AgentGrantError::Denied)
        );
        assert_eq!(
            grants.grant_notes_read(
                a.principal, x, Capability::NotesRead, GrantScope::Action, 0, None
            ),
            Err(AgentGrantError::Denied)
        );
        assert_eq!(grants.authorize_notes_read(a, x), Err(AgentGrantError::Denied));
        assert_eq!(grants.authorize_notes_read(b, y), Err(AgentGrantError::Denied));
        assert_eq!(grants.grant_notes_read(a.principal, x, Capability::NotesRead, GrantScope::WholeVault, 0, None), Ok(1));
        assert_eq!(grants.grant_notes_read(b.principal, y, Capability::NotesRead, GrantScope::WholeVault, 0, None), Ok(1));

        assert!(grants.authorize_notes_read(a, x).is_ok());
        assert!(grants.authorize_notes_read(b, y).is_ok());
        assert_eq!(grants.authorize_notes_read(a, y), Err(AgentGrantError::Denied));
        assert_eq!(grants.authorize_notes_read(b, x), Err(AgentGrantError::Denied));

        let forged = HostVaultRegistration::from_host_custody(x.vault, [99; 32]).unwrap();
        assert_eq!(grants.authorize_notes_read(a, forged), Err(AgentGrantError::InvalidBinding));
        assert_eq!(grants.register_host_vault(forged), Err(AgentGrantError::InvalidBinding));
        let duplicate_root = HostVaultRegistration::from_host_custody(
            VaultId::new_for_host(),
            x.binding_digest,
        ).unwrap();
        assert_eq!(
            grants.register_host_vault(duplicate_root),
            Err(AgentGrantError::InvalidBinding),
            "the same physical binding must never be enrolled as a second vault"
        );
        assert_eq!(grants.authorize_notes_read(a, x).unwrap().vault, x.vault);
    }

    #[test]
    fn revoked_grant_is_durable_and_old_lease_is_stale() {
        let dir = tempdir().unwrap();
        let path = dir.path().join("grants.sqlite3");
        let mut credentials =
            AgentCredentialStore::open(&dir.path().join("credentials.sqlite3")).unwrap();
        let agent = issued(&mut credentials, "Reader");
        let root = registered(17);

        let mut grants = AgentVaultGrantStore::provision_new(&path).unwrap();
        grants.register_host_vault(root).unwrap();
        let epoch = grants.grant_notes_read(agent.principal, root, Capability::NotesRead, GrantScope::WholeVault, 0, None).unwrap();
        let lease = grants.authorize_notes_read(agent, root).unwrap();
        assert_eq!(grants.revalidate_read_lease(&lease, agent, root), Ok(()));
        let next = grants.revoke_notes_read(agent.principal, root, epoch).unwrap();
        assert!(next > epoch);
        assert_eq!(
            grants.revalidate_read_lease(&lease, agent, root),
            Err(AgentGrantError::Denied)
        );
        drop(grants);

        let reopened = AgentVaultGrantStore::open_existing(&path).unwrap();
        assert_eq!(reopened.authorize_notes_read(agent, root), Err(AgentGrantError::Denied));
    }

    #[test]
    fn cas_epoch_and_expiry_fail_closed() {
        let dir = tempdir().unwrap();
        let path = dir.path().join("grants.sqlite3");
        let mut credentials =
            AgentCredentialStore::open(&dir.path().join("credentials.sqlite3")).unwrap();
        let agent = issued(&mut credentials, "Short-lived");
        let root = registered(9);
        let mut first = AgentVaultGrantStore::provision_new(&path).unwrap();
        first.register_host_vault(root).unwrap();
        let mut second = AgentVaultGrantStore::open_existing(&path).unwrap();
        let expiry = now().unwrap() + 60;
        assert_eq!(
            first.grant_notes_read(agent.principal, root, Capability::NotesRead, GrantScope::WholeVault, 0, Some(expiry)),
            Ok(1)
        );
        assert_eq!(
            second.grant_notes_read(agent.principal, root, Capability::NotesRead, GrantScope::WholeVault, 0, None),
            Err(AgentGrantError::StaleEpoch)
        );
        let old = first.authorize_notes_read(agent, root).unwrap();
        assert_eq!(second.grant_notes_read(agent.principal, root, Capability::NotesRead, GrantScope::WholeVault, 1, None), Ok(2));
        assert_eq!(
            first.revalidate_read_lease(&old, agent, root),
            Err(AgentGrantError::StaleEpoch)
        );
        first.db.execute(
            "UPDATE agent_vault_grants SET expires_at=1",
            [],
        ).unwrap();
        assert_eq!(second.authorize_notes_read(agent, root), Err(AgentGrantError::Denied));
    }

    #[test]
    fn missing_database_wrong_schema_and_corrupt_registration_reject() {
        let dir = tempdir().unwrap();
        let path = dir.path().join("grants.sqlite3");
        assert!(matches!(
            AgentVaultGrantStore::open_existing(&path),
            Err(AgentGrantError::StoreUnavailable)
        ));
        let mut grants = AgentVaultGrantStore::provision_new(&path).unwrap();
        let root = registered(42);
        grants.register_host_vault(root).unwrap();
        assert!(matches!(
            AgentVaultGrantStore::provision_new(&path),
            Err(AgentGrantError::StoreUnavailable)
        ));
        drop(grants);
        let direct = Connection::open(&path).unwrap();
        direct.execute_batch("DROP TABLE agent_vault_audit;").unwrap();
        drop(direct);
        assert!(matches!(
            AgentVaultGrantStore::open_existing(&path),
            Err(AgentGrantError::CorruptStore)
        ));
    }
