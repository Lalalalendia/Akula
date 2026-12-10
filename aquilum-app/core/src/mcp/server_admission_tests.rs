    use super::*;
    use serde_json::json;
    use std::io::{self, Read, Write};
    use std::net::Shutdown;
    use std::sync::atomic::AtomicUsize;
    use std::sync::mpsc;
    use std::time::Duration;

    const TOKEN: &str = "test-token-123";

    fn start(call: SharedToolCaller) -> (RunningServer, String) {
        let server = RunningServer::start(0, TOKEN.to_owned(), call).unwrap();
        let url = format!("http://127.0.0.1:{}/mcp", server.port());
        (server, url)
    }

    fn server() -> (RunningServer, String) {
        start(Arc::new(|name: &str, _arguments: &Value| {
            Ok(json!({ "echo": name }))
        }))
    }

    fn slow_tool(pause: Duration) -> SharedToolCaller {
        Arc::new(move |_name: &str, _arguments: &Value| {
            thread::sleep(pause);
            Ok(Value::Null)
        })
    }

    fn initialize() -> String {
        json!({
            "jsonrpc": "2.0",
            "id": 1,
            "method": "initialize",
            "params": {
                "protocolVersion": protocol::PROTOCOL_VERSION,
                "capabilities": {},
                "clientInfo": { "name": "Akula HTTP test", "version": "1.0" }
            }
        })
        .to_string()
    }

    fn tool_call(name: &str) -> String {
        json!({
            "jsonrpc": "2.0",
            "id": 2,
            "method": "tools/call",
            "params": { "name": name, "arguments": {} },
        })
        .to_string()
    }

    fn bearer() -> String {
        format!("Bearer {TOKEN}")
    }

    fn status(outcome: Result<ureq::Response, ureq::Error>) -> Option<u16> {
        match outcome {
            Ok(response) => Some(response.status()),
            Err(ureq::Error::Status(status, _)) => Some(status),
            Err(_) => None,
        }
    }

    fn head(extra: &str) -> String {
        format!("POST /mcp HTTP/1.1\r\nHost: 127.0.0.1\r\nAuthorization: Bearer {TOKEN}\r\n{extra}\r\n")
    }

    fn sized(body: &str, extra: &str) -> String {
        let head = head(&format!("Content-Length: {}\r\n{extra}", body.len()));
        format!("{head}{body}")
    }

    struct Answer {
        status: u16,
        connection: String,
        body: String,
    }

    struct Client {
        stream: TcpStream,
        received: Vec<u8>,
    }

    impl Client {
        fn connect(server: &RunningServer) -> Self {
            let stream = TcpStream::connect((Ipv4Addr::LOCALHOST, server.port())).unwrap();
            stream.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
            Self {
                stream,
                received: Vec::new(),
            }
        }

        fn send(&mut self, text: &str) {
            self.stream.write_all(text.as_bytes()).unwrap();
        }

        fn answer(&mut self) -> Answer {
            loop {
                if let Some(answer) = self.parse() {
                    return answer;
                }
                let mut chunk = [0; 4096];
                let read = self.stream.read(&mut chunk).unwrap();
                assert!(read > 0, "сервер закрыл соединение, не ответив");
                self.received.extend_from_slice(&chunk[..read]);
            }
        }

        fn parse(&mut self) -> Option<Answer> {
            let mut headers = [httparse::EMPTY_HEADER; 16];
            let mut response = httparse::Response::new(&mut headers);
            let httparse::Status::Complete(head) = response.parse(&self.received).unwrap() else {
                return None;
            };
            let header = |name: &str| {
                response
                    .headers
                    .iter()
                    .find(|header| header.name.eq_ignore_ascii_case(name))
                    .map(|header| String::from_utf8_lossy(header.value).into_owned())
                    .unwrap_or_default()
            };
            let length = header("content-length").parse().unwrap_or(0);
            if self.received.len() < head + length {
                return None;
            }
            let answer = Answer {
                status: response.code.unwrap(),
                connection: header("connection"),
                body: String::from_utf8_lossy(&self.received[head..head + length]).into_owned(),
            };
            self.received.drain(..head + length);
            Some(answer)
        }

        fn hung_up(&mut self) -> bool {
            match self.stream.read(&mut [0; 1]) {
                Ok(read) => read == 0,
                Err(error) => !matches!(
                    error.kind(),
                    io::ErrorKind::WouldBlock | io::ErrorKind::TimedOut
                ),
            }
        }
    }

    /// Opt-in official conformance fixture: actual MCP tool router, disposable Core.
    #[test]
    #[ignore = "started by scripts/mcp-conformance-smoke.sh"]
    fn isolated_conformance_fixture_serves_temporary_core() {
        use crate::app_core::{Core, CoreEvent};
        use std::fs;
        use std::path::PathBuf;
        use std::time::Instant;

        let port_file = PathBuf::from(
            std::env::var_os("AKAI_MCP_PORT_FILE").expect("AKAI_MCP_PORT_FILE must be set"),
        );
        let stop_file = PathBuf::from(
            std::env::var_os("AKAI_MCP_STOP_FILE").expect("AKAI_MCP_STOP_FILE must be set"),
        );
        let token = std::env::var("AKAI_MCP_TEST_BEARER").expect("fixture bearer required");
        assert!(token.len() >= 32);
        let dir = tempfile::tempdir().unwrap();
        let appdata = dir.path().join("appdata");
        let vault = dir.path().join("vault");
        fs::create_dir_all(&appdata).unwrap();
        fs::create_dir_all(&vault).unwrap();
        let root = fs::canonicalize(&vault).unwrap();
        let core = Core::open(&appdata, Arc::new(|_: CoreEvent| {}));
        core.ui_state.resolve_workspace(root.to_str().unwrap(), 1).unwrap();
        // SDK smoke uses the same File Gate and revisions as installed Akula.
        // All data and credentials are disposable.
        crate::files::gate::create(
            &core,
            &root.join("Conformance.md"),
            "# Conformance\n\nTemporary note.\n",
            crate::history::Source::Agent,
            None,
        )
        .unwrap();
        if let Some(path) = std::env::var_os("AKAI_MCP_WORKSPACE_FILE") {
            fs::write(path, root.to_string_lossy().as_bytes()).unwrap();
        }
        let tool_core = Arc::clone(&core);
        let server = RunningServer::start(
            0,
            token,
            Arc::new(move |name, args| crate::mcp::tools::call(&tool_core, name, args)),
        )
        .unwrap();
        fs::write(&port_file, server.port().to_string()).unwrap();
        eprintln!("AKAI_MCP_FIXTURE_STARTED port={} temporary=true", server.port());

        let start = Instant::now();
        while !stop_file.is_file() && start.elapsed() < Duration::from_secs(420) {
            thread::sleep(Duration::from_millis(100));
        }
        let stopped = stop_file.is_file();
        server.stop();
        core.shutdown();
        assert!(stopped, "isolated conformance fixture timed out");
    }

    #[test]
    fn answers_an_authorized_request_with_json() {
        let (server, url) = server();
        let response = ureq::post(&url)
            .set("Authorization", &bearer())
            .send_string(&initialize())
            .unwrap();
        assert_eq!(response.status(), 200);
        assert!(response.header("Content-Type").unwrap().contains("application/json"));
        let body: Value = serde_json::from_str(&response.into_string().unwrap()).unwrap();
        assert_eq!(body["result"]["serverInfo"]["name"], "aquilum");
        server.stop();
    }

    #[test]
    fn explicit_http_protocol_version_is_checked_before_any_tool_call() {
        let invoked = Arc::new(AtomicUsize::new(0));
        let calls = Arc::clone(&invoked);
        let (server, url) = start(Arc::new(move |_name, _args| {
            calls.fetch_add(1, Ordering::SeqCst);
            Ok(Value::Null)
        }));
        let call = tool_call("read_note");

        let allowed = ureq::post(&url)
            .set("Authorization", &bearer())
            .set("MCP-Protocol-Version", protocol::PROTOCOL_VERSION)
            .send_string(&call)
            .unwrap();
        assert_eq!(allowed.status(), 200);
        assert_eq!(invoked.load(Ordering::SeqCst), 1);

        for requested in ["2025-11-25", "2026-07-28", "2099-01-01", ""] {
            let denied = ureq::post(&url)
                .set("Authorization", &bearer())
                .set("MCP-Protocol-Version", requested)
                .send_string(&call)
                .unwrap_err();
            assert_eq!(status(Err(denied)), Some(400), "{requested}");
            assert_eq!(invoked.load(Ordering::SeqCst), 1);
        }

        let mut duplicate = Client::connect(&server);
        duplicate.send(&sized(
            &call,
            "MCP-Protocol-Version: 2025-06-18\r\nMCP-Protocol-Version: 2026-07-28\r\n",
        ));
        assert_eq!(duplicate.answer().status, 400);
        assert_eq!(invoked.load(Ordering::SeqCst), 1);

        // Authorization is evaluated first. A remote process cannot learn
        // an accepted protocol version without a valid bearer.
        let unauthorized = ureq::post(&url)
            .set("MCP-Protocol-Version", "2026-07-28")
            .send_string(&call)
            .unwrap_err();
        assert_eq!(status(Err(unauthorized)), Some(401));
        server.stop();
    }

    #[test]
    fn rejects_a_request_without_a_valid_token() {
        let (server, url) = server();
        let anonymous = ureq::post(&url).send_string(&initialize()).unwrap_err();
        let wrong = ureq::post(&url)
            .set("Authorization", "Bearer another-token")
            .send_string(&initialize())
            .unwrap_err();
        assert!(matches!(anonymous, ureq::Error::Status(401, _)));
        assert!(matches!(wrong, ureq::Error::Status(401, _)));
        server.stop();
    }

    #[test]
    fn scoped_agent_http_rejects_legacy_token_and_exposes_no_tools() {
        let dir = tempfile::tempdir().unwrap();
        let mut credential_store =
            AgentCredentialStore::open(&dir.path().join("agent-creds.sqlite3")).unwrap();
        let mut agent_a = credential_store.issue_principal("A", None).unwrap();
        let mut agent_b = credential_store.issue_principal("B", None).unwrap();
        let bearer_a = agent_a.take_bearer_once().unwrap();
        let bearer_b = agent_b.take_bearer_once().unwrap();
        let store = Arc::new(Mutex::new(credential_store));
        let server = RunningServer::start_scoped_deny_all(0, Arc::clone(&store)).unwrap();
        let url = format!("http://127.0.0.1:{}/mcp", server.port());

        // No credential, unknown credential or the historical global bearer
        // may ever trigger an MCP tool in a scoped listener.
        for unauthorized in [None, Some(TOKEN), Some("unknown-credential")] {
            let mut request = ureq::post(&url);
            if let Some(token) = unauthorized {
                request = request.set("Authorization", &format!("Bearer {token}"));
            }
            let denied = request.send_string(&initialize()).unwrap_err();
            assert_eq!(status(Err(denied)), Some(401));
        }

        for token in [bearer_a.as_str(), bearer_b.as_str()] {
            let bearer_header = format!("Bearer {token}");
            let initialized: Value = ureq::post(&url)
                .set("Authorization", &bearer_header)
                .send_string(&initialize())
                .unwrap()
                .into_string()
                .map(|raw| serde_json::from_str(&raw).unwrap())
                .unwrap();
            assert_eq!(initialized["result"]["serverInfo"]["name"], "aquilum");
            let listed: Value = ureq::post(&url)
                .set("Authorization", &bearer_header)
                .send_string(&json!({
                    "jsonrpc":"2.0","id":3,"method":"tools/list"
                }).to_string())
                .unwrap()
                .into_string()
                .map(|raw| serde_json::from_str(&raw).unwrap())
                .unwrap();
            assert_eq!(listed["result"]["tools"].as_array().unwrap().len(), 0);
            let denied_tool: Value = ureq::post(&url)
                .set("Authorization", &bearer_header)
                .send_string(&tool_call("read_note"))
                .unwrap()
                .into_string()
                .map(|raw| serde_json::from_str(&raw).unwrap())
                .unwrap();
            assert_eq!(denied_tool["result"]["isError"], true);
            assert!(denied_tool["result"]["content"][0]["text"]
                .as_str()
                .unwrap()
                .contains("MCP_AGENT_SCOPE_DENIED"));
        }

        // A long-lived TCP connection must not cache a principal/session
        // across HTTP requests. Revoke the same bearer *between* two writes
        // to exactly the same socket: the second request must fail with 401.
        let mut persistent = Client::connect(&server);
        let body = initialize();
        let same_socket = format!(
            "POST /mcp HTTP/1.1\r\nHost: 127.0.0.1\r\nAuthorization: Bearer {}\r\nContent-Length: {}\r\n\r\n{}",
            bearer_b.as_str(), body.len(), body
        );
        persistent.send(&same_socket);
        assert_eq!(persistent.answer().status, 200);
        store.lock().unwrap().revoke(agent_b.credential).unwrap();
        persistent.send(&same_socket);
        assert_eq!(persistent.answer().status, 401);
        assert!(persistent.hung_up());

        // A fresh connection with the same revoked token also fails.
        let revoked = ureq::post(&url)
            .set("Authorization", &format!("Bearer {}", bearer_b.as_str()))
            .send_string(&initialize())
            .unwrap_err();
        assert_eq!(status(Err(revoked)), Some(401));
        assert_eq!(
            ureq::post(&url)
                .set("Authorization", &format!("Bearer {}", bearer_a.as_str()))
                .send_string(&initialize())
                .unwrap()
                .status(),
            200
        );
        server.stop();
    }

    #[test]
    fn scoped_http_does_not_promote_user_minted_vault_grants_into_read_access() {
        use super::super::agent_vault_grants::{AgentVaultGrantStore, HostVaultRegistration};
        use crate::plugins::{Capability, GrantScope, VaultId};
        use std::fs;

        let dir = tempfile::tempdir().unwrap();
        let x = dir.path().join("vault-x");
        let y = dir.path().join("vault-y");
        fs::create_dir(&x).unwrap();
        fs::create_dir(&y).unwrap();
        fs::write(x.join("secret.md"), "BROKERLESS_SECRET_X").unwrap();
        fs::write(y.join("secret.md"), "BROKERLESS_SECRET_Y").unwrap();

        let mut credentials =
            AgentCredentialStore::open(&dir.path().join("agents.sqlite3")).unwrap();
        let mut agent_a = credentials.issue_principal("A", None).unwrap();
        let mut agent_b = credentials.issue_principal("B", None).unwrap();
        let bearer_a = agent_a.take_bearer_once().unwrap();
        let bearer_b = agent_b.take_bearer_once().unwrap();

        // Both receipts are SELF-ISSUED test claims. They must never be
        // interpreted as evidence of a protected installer-owned broker.
        let claim_x =
            HostVaultRegistration::from_host_custody(VaultId::new_for_host(), [31; 32])
                .unwrap();
        let claim_y =
            HostVaultRegistration::from_host_custody(VaultId::new_for_host(), [47; 32])
                .unwrap();
        let grants_path = dir.path().join("grants.sqlite3");
        let mut grants = AgentVaultGrantStore::provision_new(&grants_path).unwrap();
        grants.register_host_vault(claim_x).unwrap();
        grants.register_host_vault(claim_y).unwrap();
        grants
            .grant_notes_read(
                agent_a.principal,
                claim_x,
                Capability::NotesRead,
                GrantScope::WholeVault,
                0,
                None,
            )
            .unwrap();
        grants
            .grant_notes_read(
                agent_b.principal,
                claim_y,
                Capability::NotesRead,
                GrantScope::WholeVault,
                0,
                None,
            )
            .unwrap();
        assert!(grants
            .authorize_notes_read(
                credentials.authenticate(bearer_a.as_str()).unwrap(),
                claim_x,
            )
            .is_ok());
        assert!(grants
            .authorize_notes_read(
                credentials.authenticate(bearer_b.as_str()).unwrap(),
                claim_y,
            )
            .is_ok());
        drop(grants);
        let persisted = AgentVaultGrantStore::open_existing(&grants_path).unwrap();
        assert!(persisted
            .authorize_notes_read(
                credentials.authenticate(bearer_a.as_str()).unwrap(),
                claim_x,
            )
            .is_ok());
        drop(persisted);

        // Real HTTP admission, not an in-memory protocol mock. Valid agent
        // bearers and persisted grants alone confer NO tool authority.
        let store = Arc::new(Mutex::new(credentials));
        let server = RunningServer::start_scoped_deny_all(0, store).unwrap();
        let url = format!("http://127.0.0.1:{}/mcp", server.port());
        for bearer in [bearer_a.as_str(), bearer_b.as_str()] {
            let header = format!("Bearer {bearer}");
            let listing: Value = serde_json::from_str(
                &ureq::post(&url)
                    .set("Authorization", &header)
                    .send_string(r#"{"jsonrpc":"2.0","id":1,"method":"tools/list"}"#)
                    .unwrap()
                    .into_string()
                    .unwrap(),
            )
            .unwrap();
            assert_eq!(listing["result"]["tools"], json!([]));

            for claim in [claim_x, claim_y] {
                let request = json!({
                    "jsonrpc": "2.0",
                    "id": 2,
                    "method": "tools/call",
                    "params": {
                        "name": "read_note",
                        "arguments": {
                            "vaultId": claim.vault_id().as_uuid().to_string(),
                            "path": "secret.md"
                        }
                    }
                });
                let reply: Value = serde_json::from_str(
                    &ureq::post(&url)
                        .set("Authorization", &header)
                        .send_string(&request.to_string())
                        .unwrap()
                        .into_string()
                        .unwrap(),
                )
                .unwrap();
                assert_eq!(reply["result"]["isError"], true);
                assert_eq!(
                    reply["result"]["content"][0]["text"],
                    "MCP_AGENT_SCOPE_DENIED"
                );
                let text = reply.to_string();
                assert!(!text.contains("BROKERLESS_SECRET_X"));
                assert!(!text.contains("BROKERLESS_SECRET_Y"));
                assert!(!text.contains("vault-x"));
                assert!(!text.contains("vault-y"));
            }

            // Mixed JSON-RPC batches must not bypass denial either.
            let batch = json!([
                {"jsonrpc": "2.0", "id": 3, "method": "tools/list"},
                {
                    "jsonrpc": "2.0",
                    "id": 4,
                    "method": "tools/call",
                    "params": {"name": "read_note", "arguments": {"path": "secret.md"}}
                }
            ]);
            let reply: Value = serde_json::from_str(
                &ureq::post(&url)
                    .set("Authorization", &header)
                    .send_string(&batch.to_string())
                    .unwrap()
                    .into_string()
                    .unwrap(),
            )
            .unwrap();
            assert_eq!(reply[0]["result"]["tools"], json!([]));
            assert_eq!(reply[1]["result"]["isError"], true);
            assert_eq!(
                reply[1]["result"]["content"][0]["text"],
                "MCP_AGENT_SCOPE_DENIED"
            );
        }
        server.stop();
    }

