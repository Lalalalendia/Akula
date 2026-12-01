use super::*;
use super::super::tests::source_identity;
use super::super::super::{pin_for_host, HOST, HELPER, version};
use std::{fs, io::{Read, Write}, path::PathBuf, sync::mpsc, thread, time::Duration};

const DEADLINE: Duration = Duration::from_secs(8); #[path = "supervisor_witness.rs"] mod supervisor_witness; #[path = "resource_witness.rs"] mod resource_witness;

// Independent exact wire witness of AKM5 request Hello (6), reply Ready (9).
// Client correlation/state-machine coverage remains in akula-music itself.
const HELLO: [u8; 18] = [65, 75, 77, 53, 1, 1, 0, 0, 0, 0, 0, 0, 0, 1, 0, 0, 0, 6];
const READY: [u8; 18] = [65, 75, 77, 53, 2, 1, 0, 0, 0, 0, 0, 0, 0, 1, 0, 0, 0, 9];

fn fixture() -> (tempfile::TempDir, Session) {
    assert_eq!(std::env::var("GITHUB_ACTIONS").as_deref(), Ok("true"));
    assert_eq!(std::env::var("RUNNER_OS").as_deref(), Ok("Windows"));
    assert_eq!(std::env::var("RUNNER_ENVIRONMENT").as_deref(), Ok("github-hosted"));
    assert_eq!(std::env::var("GITHUB_EVENT_NAME").as_deref(), Ok("pull_request"));
    assert!(version::supports_music(version::actual().unwrap()));
    let source = PathBuf::from(std::env::var_os("AKULA_MUSIC_HELPER_WITNESS").expect("source-built helper required"));
    assert_eq!(source.file_name().unwrap(), HELPER);
    let identity = source_identity(&source).unwrap();
    let dir = tempfile::tempdir().unwrap();
    let host = dir.path().join(HOST);
    fs::write(&host, b"synthetic installed host").unwrap();
    fs::copy(source, dir.path().join(HELPER)).unwrap();
    let pins = pin_for_host(&host, identity).unwrap();
    (dir, Session::launch(pins).unwrap())
}

#[test]
#[ignore = "requires source-built Windows music helper from hosted CI"]
fn actual_helper_hello_over_private_stdio_and_clean_eof() {
    let (dir, mut session) = fixture();
    let mut pipes = session.take_pipes().unwrap();
    assert!(fs::OpenOptions::new().write(true).open(dir.path().join(HELPER)).is_err());
    let (tx, rx) = mpsc::sync_channel(1);
    let worker = thread::spawn(move || {
        let result = (|| -> io::Result<([u8; 18], usize, Vec<u8>)> {
            pipes.input.write_all(&HELLO)?;
            pipes.input.flush()?;
            let mut reply = [0; 18];
            pipes.output.read_exact(&mut reply)?;
            drop(pipes.input);
            let extra = pipes.output.read(&mut [0; 1])?;
            let mut diagnostic = Vec::new();
            pipes.diagnostics.take(513).read_to_end(&mut diagnostic)?;
            Ok((reply, extra, diagnostic))
        })();
        let _ = tx.send(result);
    });
    let outcome = rx.recv_timeout(DEADLINE);
    if outcome.is_err() { let _ = session.cancel(); }
    let (reply, extra, diagnostic) = outcome.expect("bounded music handshake").unwrap();
    worker.join().unwrap();
    assert_eq!(reply, READY);
    assert_eq!(extra, 0);
    assert!(diagnostic.is_empty());
    assert_eq!(session.wait(5000).unwrap(), Some(0));
    println!("AKULA_MUSIC_PRIVATE_STDIO_PASS exact_ready=1 clean_eof=1 job=1 pins=1 native_sessions=0");
}

#[test]
#[ignore = "requires source-built Windows music helper from hosted CI"]
fn closing_job_unblocks_pending_helper_read_without_replay() {
    let (_dir, mut session) = fixture();
    let pipes = session.take_pipes().unwrap();
    let super::ParentEnds { input, mut output, diagnostics } = pipes;
    let (started_tx, started_rx) = mpsc::sync_channel(1);
    let (tx, rx) = mpsc::sync_channel(1);
    let worker = thread::spawn(move || {
        let _ = started_tx.send(());
        let result = output.read(&mut [0; 1]);
        let _ = tx.send(result);
    });
    started_rx.recv_timeout(DEADLINE).unwrap();
    // With stdin still open and no Hello, helper must not answer or exit.
    assert!(matches!(rx.recv_timeout(Duration::from_millis(100)), Err(mpsc::RecvTimeoutError::Timeout)));
    assert_eq!(session.wait(0).unwrap(), None);
    session.cancel().unwrap();
    match rx.recv_timeout(DEADLINE).expect("job close must release blocked read") {
        Ok(0) => {},
        Err(e) if e.kind() == io::ErrorKind::BrokenPipe => {},
        other => panic!("unexpected pipe result after job close: {other:?}"),
    }
    worker.join().unwrap();
    drop(input);
    drop(diagnostics);
    assert!(session.wait(0).unwrap().is_some());
    println!("AKULA_MUSIC_PRIVATE_STDIO_CANCEL_PASS blocked_read=1 job_closed=1 child_exited=1 replay=0");
}
