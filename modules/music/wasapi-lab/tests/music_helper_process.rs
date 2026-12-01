#![cfg(windows)]
use akula_music_wasapi_lab::external::{Control, ipc::{self as wire, Command, Request, Response, Fault}};
use std::{io::Write, process::{Command as Process, Output, Stdio}, thread, time::{Duration, Instant}};

fn encode(rows: &[(u64, Command)]) -> Vec<u8> {
    let mut out = Vec::new();
    for &(id, command) in rows { wire::write_request(&mut out, &Request { id, command }).unwrap(); }
    out
}
fn run(args: &[&str], input: &[u8]) -> Output {
    let mut child = Process::new(env!("CARGO_BIN_EXE_akula-music"))
        .args(args).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().unwrap();
    let mut stdin = child.stdin.take().unwrap();
    let written = stdin.write_all(input);
    drop(stdin);
    let until = Instant::now() + Duration::from_secs(8);
    loop {
        if child.try_wait().unwrap().is_some() { break; }
        if Instant::now() >= until {
            let _ = child.kill(); let _ = child.wait();
            panic!("helper did not exit after EOF");
        }
        thread::sleep(Duration::from_millis(10));
    }
    // A fatal handshake may close stdin before the write. Never replay.
    if let Err(e) = written { assert_eq!(e.kind(), std::io::ErrorKind::BrokenPipe); }
    child.wait_with_output().unwrap()
}
fn replies(output: &Output) -> Vec<wire::Reply> {
    let mut bytes = output.stdout.as_slice();
    let mut out = Vec::new();
    while let Some(reply) = wire::read_reply(&mut bytes).unwrap() { out.push(reply); }
    out
}

#[test]
fn real_helper_binary_handshake_and_stale_control_over_inherited_pipes() {
    let data = encode(&[(1, Command::Hello), (2, Command::Control { selection: 1, command: Control::Next }),
        (3, Command::Confirm { selection: 2 })]);
    let output = run(&["--stdio-v5"], &data);
    assert!(output.status.success()); assert!(output.stderr.is_empty());
    let r = replies(&output);
    assert_eq!(r, vec![wire::Reply { id: 1, response: Response::Ready },
        wire::Reply { id: 2, response: Response::Error(Fault::Stale) },
        wire::Reply { id: 3, response: Response::Error(Fault::Stale) }]);
}

#[test]
fn real_helper_rejects_replayed_id_and_incompatible_or_truncated_frame() {
    let replay = encode(&[(1, Command::Hello), (1, Command::Confirm { selection: 1 })]);
    let result = run(&["--stdio-v5"], &replay);
    assert!(!result.status.success()); assert_eq!(replies(&result).len(), 1);
    let mut bad = encode(&[(1, Command::Hello)]); bad[3] = b'4';
    let result = run(&["--stdio-v5"], &bad);
    assert!(!result.status.success()); assert!(result.stdout.is_empty());
    let mut truncated = encode(&[(1, Command::Hello)]); truncated.pop();
    let result = run(&["--stdio-v5"], &truncated);
    assert!(!result.status.success()); assert!(result.stdout.is_empty());
}

#[test]
fn real_helper_rejects_argv_and_exits_cleanly_on_empty_pipe() {
    assert!(!run(&[], &[]).status.success());
    assert!(!run(&["--stdio-v1"], &[]).status.success());
    assert!(!run(&["--stdio-v2"], &[]).status.success());
    assert!(!run(&["--stdio-v3"], &[]).status.success());
    assert!(!run(&["--stdio-v4"], &[]).status.success());
    assert!(!run(&["--stdio-v5", "extra"], &[]).status.success());
    let output = run(&["--stdio-v5"], &[]);
    assert!(output.status.success()); assert!(output.stdout.is_empty());
}


#[test]
fn portable_host_client_handshake_with_actual_helper_and_clean_eof() {
    use akula_music_wasapi_lab::external::ipc::client::Client;
    use std::sync::mpsc;
    let mut child = Process::new(env!("CARGO_BIN_EXE_akula-music"))
        .arg("--stdio-v5").stdin(Stdio::piped()).stdout(Stdio::piped())
        .stderr(Stdio::null()).spawn().unwrap();
    let input = child.stdin.take().unwrap();
    let output = child.stdout.take().unwrap();
    let (tx, rx) = mpsc::sync_channel(1);
    let worker = thread::spawn(move || {
        let ok = match Client::connect(output, input) {
            Ok(client) => { let open = !client.is_closed(); drop(client); open }
            Err(_) => false,
        };
        let _ = tx.send(ok);
    });
    let handshake = rx.recv_timeout(Duration::from_secs(8));
    let until = Instant::now() + Duration::from_secs(8);
    let exit = loop {
        if let Some(status) = child.try_wait().unwrap() { break Some(status); }
        if handshake.is_err() || Instant::now() >= until {
            let _ = child.kill(); let _ = child.wait(); break None;
        }
        thread::sleep(Duration::from_millis(10));
    };
    worker.join().unwrap();
    assert_eq!(handshake.unwrap(), true);
    assert!(exit.is_some_and(|status| status.success()));
}
