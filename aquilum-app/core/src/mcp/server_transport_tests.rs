    #[test]
    fn host_allowlist_rejects_dns_rebinding_and_port_spoofing() {
        let port = 8787;
        for allowed in [
            "127.0.0.1",
            "127.0.0.1:8787",
            "localhost",
            "LOCALHOST:8787",
            "[::1]:8787",
        ] {
            assert!(
                is_loopback_host(allowed, port),
                "valid local host: {allowed}"
            );
        }
        for forbidden in [
            "",
            "attacker.example",
            "attacker.example:8787",
            "localhost.evil.example:8787",
            "127.0.0.1.evil.example",
            "localhost@evil.example",
            "127.0.0.1, attacker.example",
            "http://127.0.0.1:8787",
            "localhost:8788",
            "localhost:0",
            "localhost:",
            "localhost:8787:1",
            "[::1]@evil.example",
            "[::ffff:127.0.0.1]:8787",
            "2130706433:8787",
            "0x7f000001:8787",
        ] {
            assert!(
                !is_loopback_host(forbidden, port),
                "unexpectedly allowed Host: {forbidden}"
            );
        }
    }

    #[test]
    fn rejects_foreign_missing_and_duplicate_host_before_tool_dispatch() {
        let invoked = Arc::new(AtomicUsize::new(0));
        let calls = Arc::clone(&invoked);
        let (server, _) = start(Arc::new(move |_name, _arguments| {
            calls.fetch_add(1, Ordering::SeqCst);
            Ok(Value::Null)
        }));
        let body = tool_call("read_note");

        let send_with_host = |host_headers: &str| -> Answer {
            let mut client = Client::connect(&server);
            let message = format!(
                "POST /mcp HTTP/1.1\r\n{host_headers}Authorization: Bearer {TOKEN}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            );
            client.send(&message);
            client.answer()
        };

        for valid in [
            format!("Host: localhost:{}\r\n", server.port()),
            format!("Host: 127.0.0.1:{}\r\n", server.port()),
            "Host: localhost\r\n".to_owned(),
        ] {
            assert_eq!(send_with_host(&valid).status, 200);
        }
        assert_eq!(invoked.load(Ordering::SeqCst), 3);

        let wrong_port = if server.port() == u16::MAX {
            server.port() - 1
        } else {
            server.port() + 1
        };
        for forbidden in [
            "Host: attacker.example\r\n".to_owned(),
            format!("Host: attacker.example:{}\r\n", server.port()),
            format!("Host: localhost.evil.example:{}\r\n", server.port()),
            format!("Host: localhost:{wrong_port}\r\n"),
            "Host: 127.0.0.1@attacker.example\r\n".to_owned(),
        ] {
            assert_eq!(send_with_host(&forbidden).status, 403, "{forbidden}");
            assert_eq!(invoked.load(Ordering::SeqCst), 3);
        }
        for malformed in [
            String::new(),
            "Host: \r\n".to_owned(),
            "Host: localhost\r\nHost: localhost\r\n".to_owned(),
        ] {
            assert_eq!(send_with_host(&malformed).status, 400, "{malformed}");
            assert_eq!(invoked.load(Ordering::SeqCst), 3);
        }
        server.stop();
    }

    #[test]
    fn accepts_the_bearer_scheme_in_any_case() {
        let (server, url) = server();
        let response = ureq::post(&url)
            .set("Authorization", &format!("BEARER {TOKEN}"))
            .send_string(&initialize())
            .unwrap();
        assert_eq!(response.status(), 200);
        server.stop();
    }

    #[test]
    fn rejects_a_foreign_origin_even_with_a_valid_token() {
        let (server, url) = server();
        let error = ureq::post(&url)
            .set("Authorization", &bearer())
            .set("Origin", "https://evil.example")
            .send_string(&initialize())
            .unwrap_err();
        assert!(matches!(error, ureq::Error::Status(403, _)));
        server.stop();
    }

    #[test]
    fn accepts_a_notification_without_a_body() {
        let (server, url) = server();
        let response = ureq::post(&url)
            .set("Authorization", &bearer())
            .send_string(&json!({ "jsonrpc": "2.0", "method": "notifications/initialized" }).to_string())
            .unwrap();
        assert_eq!(response.status(), 202);
        server.stop();
    }

    #[test]
    fn refuses_methods_other_than_post() {
        let (server, url) = server();
        let error = ureq::get(&url)
            .set("Authorization", &bearer())
            .call()
            .unwrap_err();
        let ureq::Error::Status(405, response) = error else {
            panic!("ожидался 405, пришло {error}");
        };
        assert_eq!(response.header("Allow"), Some("POST"));
        server.stop();
    }

    #[test]
    fn accepts_only_real_loopback_origins() {
        assert!(is_loopback_origin("http://127.0.0.1:1420"));
        assert!(is_loopback_origin("http://localhost"));
        assert!(is_loopback_origin("http://[::1]:8080"));
        assert!(!is_loopback_origin("http://localhost.evil.example"));
        assert!(!is_loopback_origin("http://127.0.0.1.evil.example"));
        assert!(!is_loopback_origin("http://[::1]@evil.example"));
        assert!(!is_loopback_origin("https://localhost"));
        assert!(!is_loopback_origin("null"));
    }

    #[test]
    fn rejects_an_origin_that_only_looks_like_loopback() {
        let (server, url) = server();
        let error = ureq::post(&url)
            .set("Authorization", &bearer())
            .set("Origin", "http://localhost.evil.example")
            .send_string(&initialize())
            .unwrap_err();
        assert!(matches!(error, ureq::Error::Status(403, _)));
        server.stop();
    }

    #[test]
    fn answers_every_short_lived_connection_while_a_tool_is_slow() {
        let (server, url) = start(slow_tool(Duration::from_millis(20)));
        for attempt in 0..40 {
            let response = ureq::post(&url)
                .set("Authorization", &bearer())
                .set("Connection", "close")
                .send_string(&tool_call("slow"))
                .unwrap_or_else(|error| panic!("запрос {attempt}: {error}"));
            assert_eq!(response.status(), 200);
            assert_eq!(response.header("Connection"), Some("close"));
        }
        server.stop();
    }

    #[test]
    fn reclaims_idle_keep_alive_before_refusing_new_work() {
        use std::time::Instant;
        let (server, _) = server();
        let mut held = (0..MAX_CONNECTIONS)
            .map(|_| {
                let mut client = Client::connect(&server);
                client.send(&sized(&tool_call("held"), ""));
                assert_eq!(client.answer().status, 200);
                client
            })
            .collect::<Vec<_>>();

        // Wait until each completed response is registered as idle. Selecting
        // its ID proves the exact client reclaimed, not merely that a fresh
        // response happened after a timeout.
        let mut reclaimed_id = None;
        for _ in 0..2500 {
            let slots = lock(&server.endpoint.open);
            if slots.count == MAX_CONNECTIONS && slots.idle.len() == MAX_CONNECTIONS {
                reclaimed_id = slots.idle.first().map(|idle| idle.id as usize);
                break;
            }
            drop(slots);
            thread::sleep(Duration::from_millis(2));
        }
        let reclaimed_id = reclaimed_id.expect("16 keep-alive connections became idle");
        assert!(reclaimed_id < MAX_CONNECTIONS);

        let start = Instant::now();
        let mut waiting = Client::connect(&server);
        waiting.send(&sized(&tool_call("waiting"), ""));
        let answer = waiting.answer();
        assert_eq!(answer.status, 200);
        assert!(answer.body.contains("waiting"));
        assert!(start.elapsed() < Duration::from_secs(3), "idle reclamation was too slow");
        assert!(held[reclaimed_id].hung_up(), "idle victim wasn't disconnected");
        assert_eq!(lock(&server.endpoint.open).count, MAX_CONNECTIONS);
        drop(waiting);
        drop(held);
        server.stop();
    }

    #[test]
    fn partial_header_after_keep_alive_stops_idle_reclamation() {
        let (server, _) = server();
        let mut held = (0..MAX_CONNECTIONS)
            .map(|_| {
                let mut client = Client::connect(&server);
                client.send(&sized(&initialize(), ""));
                assert_eq!(client.answer().status, 200);
                client
            })
            .collect::<Vec<_>>();

        let mut all_idle = false;
        for _ in 0..2500 {
            if lock(&server.endpoint.open).idle.len() == MAX_CONNECTIONS {
                all_idle = true;
                break;
            }
            thread::sleep(Duration::from_millis(2));
        }
        assert!(all_idle, "pooled connections never became idle");

        let partial = sized(&tool_call("partially-framed"), "");
        assert!(partial.starts_with("POST"));
        held[0].send(&partial[..1]);

        let mut became_active = false;
        for _ in 0..2500 {
            let slots = lock(&server.endpoint.open);
            if slots.idle.len() == MAX_CONNECTIONS - 1
                && slots.idle.iter().all(|idle| idle.id != 0)
            {
                became_active = true;
                break;
            }
            drop(slots);
            thread::sleep(Duration::from_millis(2));
        }
        assert!(became_active, "first header byte must clear idle registration");

        let mut incoming = Client::connect(&server);
        incoming.send(&sized(&tool_call("fresh"), ""));
        assert_eq!(incoming.answer().status, 200);

        // The in-progress header is not a reclamation victim: finish and
        // process it while a *different* already-idle socket was evicted.
        held[0].send(&partial[1..]);
        let original = held[0].answer();
        assert_eq!(original.status, 200);
        assert!(original.body.contains("partially-framed"));

        drop(incoming);
        drop(held);
        server.stop();
    }

    #[test]
    fn returns_bounded_503_when_all_sockets_are_mid_request() {
        use std::time::Instant;
        let (server, _) = server();
        let mut active = (0..MAX_CONNECTIONS)
            .map(|_| {
                let mut client = Client::connect(&server);
                // Authorized, but intentionally incomplete body: this socket
                // is NOT idle and must not be evicted under pressure.
                client.send(&head("Content-Length: 1024\r\n"));
                client
            })
            .collect::<Vec<_>>();
        let mut occupied = false;
        for _ in 0..2500 {
            let slots = lock(&server.endpoint.open);
            if slots.count == MAX_CONNECTIONS && slots.idle.is_empty() {
                occupied = true;
                break;
            }
            drop(slots);
            thread::sleep(Duration::from_millis(2));
        }
        assert!(occupied, "all 16 request slots were occupied");
        let mut overflow = Client::connect(&server);
        let start = Instant::now();
        overflow.send(&sized(&initialize(), ""));
        let refused = overflow.answer();
        assert_eq!((refused.status, refused.connection.as_str()), (503, "close"));
        assert!(start.elapsed() < Duration::from_secs(3), "overload waited for a busy socket");
        assert!(refused.body.contains("соединения заняты"));
        assert!(overflow.hung_up());

        // A busy socket must survive the overload. Completing its body
        // returns the JSON-RPC parse error, not a forced TCP disconnect.
        active[0].send(&" ".repeat(1024));
        let response = active[0].answer();
        assert_eq!(response.status, 200);
        assert!(response.body.contains("-32700"));
        drop(overflow);
        drop(active);
        server.stop();
    }

    #[test]
    fn keeps_the_connection_between_requests() {
        let (server, _) = server();
        let mut client = Client::connect(&server);
        for name in ["first", "second"] {
            client.send(&sized(&tool_call(name), ""));
            let answer = client.answer();
            assert_eq!((answer.status, answer.connection.as_str()), (200, "keep-alive"));
            assert!(answer.body.contains(name));
        }
        server.stop();
    }

    #[test]
    fn tells_a_pooled_client_how_long_an_idle_connection_lives() {
        let (server, url) = server();
        let agent = ureq::agent();
        for _ in 0..20 {
            let response = agent
                .post(&url)
                .set("Authorization", &bearer())
                .send_string(&initialize())
                .unwrap();
            assert_eq!(response.header("Keep-Alive"), Some("timeout=60"));
            response.into_string().unwrap();
        }
        server.stop();
    }

    #[test]
    fn closes_the_connection_when_the_client_asks() {
        let (server, _) = server();
        let mut client = Client::connect(&server);
        client.send(&sized(&initialize(), "Connection: close\r\n"));
        let answer = client.answer();
        assert_eq!((answer.status, answer.connection.as_str()), (200, "close"));
        let _ = client.stream.shutdown(Shutdown::Write);
        assert!(client.hung_up());
        server.stop();
    }

    #[test]
    fn waits_for_the_body_after_100_continue() {
        let (server, _) = server();
        let mut client = Client::connect(&server);
        let body = initialize();
        client.send(&head(&format!("Content-Length: {}\r\nExpect: 100-continue\r\n", body.len())));
        assert_eq!(client.answer().status, 100);
        let (first, rest) = body.split_at(10);
        client.send(first);
        thread::sleep(Duration::from_millis(20));
        client.send(rest);
        assert!(client.answer().body.contains("serverInfo"));
        server.stop();
    }

    #[test]
    fn reads_a_chunked_body_with_trailers() {
        let (server, _) = server();
        let mut client = Client::connect(&server);
        let body = initialize();
        let (first, rest) = body.split_at(10);
        client.send(&format!(
            "{}{:x}\r\n{first}\r\n{:x}\r\n{rest}\r\n0\r\nX-Trailer: yes\r\n\r\n",
            head("Transfer-Encoding: chunked\r\n"),
            first.len(),
            rest.len()
        ));
        assert!(client.answer().body.contains("serverInfo"));
        server.stop();
    }

    #[test]
    fn refuses_a_chunked_body_over_the_limit() {
        let (server, url) = server();
        let endless = io::repeat(b' ').take(MAX_BODY_BYTES + 1);
        let error = ureq::post(&url)
            .set("Authorization", &bearer())
            .send(endless)
            .unwrap_err();
        let ureq::Error::Status(413, response) = error else {
            panic!("ожидался 413, пришло {error}");
        };
        assert_eq!(response.header("Connection"), Some("close"));
        server.stop();
    }

    #[test]
    fn answers_an_oversized_body_instead_of_resetting() {
        let (server, url) = server();
        let error = ureq::post(&url)
            .set("Authorization", &bearer())
            .send_string(&"x".repeat(MAX_BODY_BYTES as usize + 1))
            .unwrap_err();
        assert!(matches!(error, ureq::Error::Status(413, _)), "{error}");
        server.stop();
    }

    mod throughput_probe {
        include!("server/throughput_probe.rs");
    }

    mod real_file_gate {
        include!("server/real_file_gate.rs");
    }

    #[test]
    fn parallel_reads_are_bounded_and_never_overlap_exclusive_writes() {
        use std::sync::Barrier;

        let active_reads = Arc::new(AtomicUsize::new(0));
        let active_writer = Arc::new(AtomicBool::new(false));
        let max_reads = Arc::new(AtomicUsize::new(0));
        let violation = Arc::new(AtomicBool::new(false));
        let (reads, writer, peak, conflict) = (
            Arc::clone(&active_reads),
            Arc::clone(&active_writer),
            Arc::clone(&max_reads),
            Arc::clone(&violation),
        );
        let (server, url) = start(Arc::new(move |name, _| {
            if name == "read_note" {
                let running = reads.fetch_add(1, Ordering::SeqCst) + 1;
                peak.fetch_max(running, Ordering::SeqCst);
                if writer.load(Ordering::SeqCst) {
                    conflict.store(true, Ordering::SeqCst);
                }
                thread::sleep(Duration::from_millis(45));
                if writer.load(Ordering::SeqCst) {
                    conflict.store(true, Ordering::SeqCst);
                }
                reads.fetch_sub(1, Ordering::SeqCst);
            } else {
                if writer.swap(true, Ordering::SeqCst) || reads.load(Ordering::SeqCst) != 0 {
                    conflict.store(true, Ordering::SeqCst);
                }
                thread::sleep(Duration::from_millis(20));
                if reads.load(Ordering::SeqCst) != 0 {
                    conflict.store(true, Ordering::SeqCst);
                }
                writer.store(false, Ordering::SeqCst);
            }
            Ok(Value::Null)
        }));

        let calls = [
            "read_note", "update_note", "read_note", "read_note", "read_note",
            "read_note", "update_note", "read_note", "read_note", "read_note",
        ];
        let gate = Arc::new(Barrier::new(calls.len() + 1));
        let workers = calls
            .into_iter()
            .map(|name| {
                let url = url.clone();
                let gate = Arc::clone(&gate);
                thread::spawn(move || {
                    gate.wait();
                    ureq::post(&url)
                        .set("Authorization", &bearer())
                        .send_string(&tool_call(name))
                        .is_ok_and(|response| response.status() == 200)
                })
            })
            .collect::<Vec<_>>();
        gate.wait();
        assert!(workers.into_iter().all(|worker| worker.join().unwrap()));
        assert!(!violation.load(Ordering::SeqCst), "write overlapped a read or a write");
        assert!(max_reads.load(Ordering::SeqCst) >= 2, "independent reads did not overlap");
        assert!(
            max_reads.load(Ordering::SeqCst) <= MAX_PARALLEL_READS,
            "reader concurrency exceeded configured limit"
        );
        server.stop();
    }

    #[test]
    fn stop_drains_admitted_reads_and_rejects_queued_mutation() {
        let finished_reads = Arc::new(AtomicUsize::new(0));
        let started_writes = Arc::new(AtomicUsize::new(0));
        let release = Arc::new((Mutex::new(false), Condvar::new()));
        let (started, entered) = mpsc::channel();
        let (finished, writes, release_in_tool) = (
            Arc::clone(&finished_reads),
            Arc::clone(&started_writes),
            Arc::clone(&release),
        );
        let (server, url) = start(Arc::new(move |name, _| {
            if name == "read_note" {
                let _ = started.send(());
                let (state, changed) = &*release_in_tool;
                let mut released = lock(state);
                while !*released {
                    released = changed.wait(released).unwrap_or_else(PoisonError::into_inner);
                }
                finished.fetch_add(1, Ordering::SeqCst);
            } else {
                writes.fetch_add(1, Ordering::SeqCst);
            }
            Ok(Value::Null)
        }));

        let readers = (0..MAX_PARALLEL_READS)
            .map(|_| {
                let url = url.clone();
                thread::spawn(move || {
                    status(
                        ureq::post(&url)
                            .set("Authorization", &bearer())
                            .send_string(&tool_call("read_note")),
                    )
                })
            })
            .collect::<Vec<_>>();
        for _ in 0..MAX_PARALLEL_READS {
            entered.recv_timeout(Duration::from_secs(5)).unwrap();
        }

        let writer = thread::spawn(move || {
            status(
                ureq::post(&url)
                    .set("Authorization", &bearer())
                    .send_string(&tool_call("update_note")),
            )
        });
        let mut waiting = false;
        for _ in 0..1000 {
            if lock(&server.endpoint.turn.state).waiting_writers == 1 {
                waiting = true;
                break;
            }
            thread::sleep(Duration::from_millis(1));
        }
        assert!(waiting, "writer was not queued behind readers");

        let stopping = Arc::clone(&server.endpoint);
        let stopping_thread = thread::spawn(move || server.stop());
        for _ in 0..1000 {
            if stopping.stopping.load(Ordering::SeqCst) {
                break;
            }
            thread::sleep(Duration::from_millis(1));
        }
        assert!(stopping.stopping.load(Ordering::SeqCst));
        let (state, changed) = &*release;
        *lock(state) = true;
        changed.notify_all();

        stopping_thread.join().unwrap();
        for read in readers {
            assert_eq!(read.join().unwrap(), Some(200));
        }
        assert_eq!(writer.join().unwrap(), Some(503));
        assert_eq!(finished_reads.load(Ordering::SeqCst), MAX_PARALLEL_READS);
        assert_eq!(started_writes.load(Ordering::SeqCst), 0);
    }

    #[test]
    fn waiting_writers_get_fifo_admission() {
        let gate = Arc::new(DispatchGate::new());
        let stopping = Arc::new(AtomicBool::new(false));
        let held_read = gate.acquire(true, &stopping).unwrap();
        let (sent, received) = mpsc::channel();
        let mut writers = Vec::new();

        for number in 0..4 {
            let waiting_gate = Arc::clone(&gate);
            let waiting_stop = Arc::clone(&stopping);
            let sender = sent.clone();
            writers.push(thread::spawn(move || {
                let _permit = waiting_gate.acquire(false, &waiting_stop).unwrap();
                sender.send(number).unwrap();
                thread::sleep(Duration::from_millis(10));
            }));
            let mut queued = false;
            for _ in 0..1000 {
                if lock(&gate.state).waiting_writers == number + 1 {
                    queued = true;
                    break;
                }
                thread::sleep(Duration::from_millis(1));
            }
            assert!(queued, "writer {number} was not queued in time");
        }

        drop(held_read);
        for expected in 0..4 {
            assert_eq!(received.recv_timeout(Duration::from_secs(5)).unwrap(), expected);
        }
        for writer in writers {
            writer.join().unwrap();
        }
    }

    #[test]
    fn queued_writer_takes_priority_over_later_readers() {
        let gate = Arc::new(DispatchGate::new());
        let stopping = Arc::new(AtomicBool::new(false));
        let active = gate.acquire(true, &stopping).unwrap();
        let (sender, receiver) = mpsc::channel();
        let write_gate = Arc::clone(&gate);
        let write_stopping = Arc::clone(&stopping);
        let writer_sender = sender.clone();
        let writer = thread::spawn(move || {
            let _permit = write_gate.acquire(false, &write_stopping).unwrap();
            writer_sender.send("writer").unwrap();
            thread::sleep(Duration::from_millis(10));
        });

        let mut seen_waiting = false;
        for _ in 0..1000 {
            if lock(&gate.state).waiting_writers == 1 {
                seen_waiting = true;
                break;
            }
            thread::sleep(Duration::from_millis(1));
        }
        assert!(seen_waiting, "writer never queued");

        let read_gate = Arc::clone(&gate);
        let read_stopping = Arc::clone(&stopping);
        let reader = thread::spawn(move || {
            let _permit = read_gate.acquire(true, &read_stopping).unwrap();
            sender.send("reader").unwrap();
        });
        drop(active);
        assert_eq!(receiver.recv_timeout(Duration::from_secs(5)).unwrap(), "writer");
        assert_eq!(receiver.recv_timeout(Duration::from_secs(5)).unwrap(), "reader");
        writer.join().unwrap();
        reader.join().unwrap();
    }

    #[test]
    fn runs_one_tool_call_at_a_time() {
        let running = Arc::new(AtomicUsize::new(0));
        let most = Arc::new(AtomicUsize::new(0));
        let (tool_running, tool_most) = (Arc::clone(&running), Arc::clone(&most));
        let (server, url) = start(Arc::new(move |_name: &str, _arguments: &Value| {
            let now = tool_running.fetch_add(1, Ordering::SeqCst) + 1;
            tool_most.fetch_max(now, Ordering::SeqCst);
            thread::sleep(Duration::from_millis(15));
            tool_running.fetch_sub(1, Ordering::SeqCst);
            Ok(Value::Null)
        }));
        let clients = (0..4)
            .map(|_| {
                let url = url.clone();
                thread::spawn(move || {
                    (0..3).all(|_| {
                        ureq::post(&url)
                            .set("Authorization", &bearer())
                            .send_string(&tool_call("tool"))
                            .is_ok_and(|response| response.status() == 200)
                    })
                })
            })
            .collect::<Vec<_>>();
        assert!(clients.into_iter().all(|client| client.join().unwrap()));
        assert_eq!(most.load(Ordering::SeqCst), 1);
        server.stop();
    }

    #[test]
    fn stop_lets_the_running_call_answer_and_refuses_the_rest() {
        let calls = Arc::new(AtomicUsize::new(0));
        let finished = Arc::new(AtomicBool::new(false));
        let (started, running) = mpsc::channel();
        let (tool_calls, tool_finished) = (Arc::clone(&calls), Arc::clone(&finished));
        let (server, url) = start(Arc::new(move |_name: &str, _arguments: &Value| {
            tool_calls.fetch_add(1, Ordering::SeqCst);
            let _ = started.send(());
            thread::sleep(Duration::from_millis(150));
            tool_finished.store(true, Ordering::SeqCst);
            Ok(Value::Null)
        }));
        let mut idle = Client::connect(&server);
        idle.send(&sized(&initialize(), ""));
        assert_eq!(idle.answer().status, 200);

        let first_url = url.clone();
        let first = thread::spawn(move || {
            status(
                ureq::post(&first_url)
                    .set("Authorization", &bearer())
                    .send_string(&tool_call("slow")),
            )
        });
        running.recv_timeout(Duration::from_secs(5)).unwrap();
        let queued = thread::spawn(move || {
            status(
                ureq::post(&url)
                    .set("Authorization", &bearer())
                    .send_string(&tool_call("queued")),
            )
        });
        thread::sleep(Duration::from_millis(30));
        server.stop();

        assert!(finished.load(Ordering::SeqCst), "остановка дождалась идущего вызова");
        assert_eq!(first.join().unwrap(), Some(200), "ответ идущего вызова дошёл");
        assert_eq!(queued.join().unwrap(), Some(503), "вызов из очереди отклонён");
        idle.send(&sized(&initialize(), ""));
        let refused = idle.answer();
        assert_eq!((refused.status, refused.connection.as_str()), (503, "close"));
        assert_eq!(calls.load(Ordering::SeqCst), 1, "после остановки инструменты не запускаются");
    }

    #[test]
    fn frees_the_port_after_stop() {
        let (server, url) = server();
        let port = server.port();
        ureq::post(&url)
            .set("Authorization", &bearer())
            .send_string(&initialize())
            .unwrap();
        server.stop();
        assert!(ureq::post(&url).send_string(&initialize()).is_err());
        let caller: SharedToolCaller = Arc::new(|_name: &str, _arguments: &Value| Ok(Value::Null));
        RunningServer::start(port, TOKEN.to_owned(), caller)
            .expect("порт освобождён и сервер поднимается снова")
            .stop();
    }
