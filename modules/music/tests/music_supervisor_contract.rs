use akula_music::external::{Capabilities, Control, MediaStatus, ProbeError,
    ipc::{self, Command, Fault, Reply, Response, supervisor::{AccessError, Answer, Operation, Phase, Supervisor}}};
use std::{sync::atomic::Ordering, thread, time::{Duration, Instant}};
#[path = "fixtures/music_supervisor.rs"] mod fixture;
use fixture::{Witness, transport}; #[path = "fixtures/music_supervisor_load.rs"] mod load;

fn wait(mut predicate: impl FnMut() -> bool) {
    let end = Instant::now() + Duration::from_secs(5);
    while !predicate() { assert!(Instant::now() < end, "supervisor witness deadline"); thread::sleep(Duration::from_millis(2)); }
}
fn status() -> MediaStatus {
    MediaStatus { source: "app".into(), title: "track".into(), artist: "".into(), album: "".into(),
        playback: "paused", position_ticks: 0, min_seek_ticks: 0, max_seek_ticks: 10_000_000, track_timing:None, artwork:None,modes:Default::default(),
        capabilities: Capabilities { next: true, ..Capabilities::default() } }
}
fn start(rows: Vec<Response>, diagnostic: Vec<u8>, timeout: Duration) -> (Supervisor, Witness) {
    let mut bytes = Vec::new();
    for (i, response) in rows.into_iter().enumerate() {
        ipc::write_reply(&mut bytes, &Reply { id: i as u64 + 1, response }).unwrap();
    }
    let (transport, witness) = transport(bytes, diagnostic);
    (Supervisor::start(move || Ok(transport), timeout).unwrap(), witness)
}
fn commands(w: &Witness) -> Vec<Command> {
    let data = w.sent.lock().unwrap();
    let mut bytes = data.as_slice();
    let mut out = Vec::new();
    while let Some(request) = ipc::read_request(&mut bytes).unwrap() { out.push(request.command); }
    out
}
fn answer(s: &mut Supervisor, op: Operation) -> Answer {
    let ticket = s.submit(op).unwrap();
    assert_eq!(s.submit(Operation::List), Err(AccessError::Busy));
    let mut reply = None;
    wait(|| { reply = s.poll().unwrap(); reply.is_some() });
    let reply = reply.unwrap(); assert_eq!(reply.ticket, ticket); reply.result.unwrap()
}
fn selected(s: &mut Supervisor) -> akula_music::external::ipc::client::Revision {
    let Answer::Listed(listing, _) = answer(s, Operation::List) else { panic!("list"); };
    let Answer::Selected(selection, _) = answer(s, Operation::Select { listing, index: 0 }) else { panic!("selection"); };
    assert_eq!(answer(s, Operation::Confirm { selection }), Answer::Confirmed);
    selection
}
fn initial() -> Vec<Response> { vec![Response::Ready, Response::Listed(vec!["app".into()]), Response::Selected(status()), Response::Confirmed] }
fn finish(s: &mut Supervisor, w: &Witness) {
    wait(|| s.join_finished());
    assert_eq!(w.cancelled.load(Ordering::SeqCst), 1);
}
#[test]
fn one_outstanding_operation_and_no_idle_messages() {
    let mut rows = initial(); rows.extend([Response::Accepted(false), Response::Cleared]);
    let (mut s, w) = start(rows, vec![], Duration::from_secs(2));
    wait(|| s.phase() == Phase::Ready);
    let selection = selected(&mut s);
    assert_eq!(answer(&mut s, Operation::Control { selection, command: Control::Next }), Answer::Accepted(false));
    assert_eq!(answer(&mut s, Operation::Clear { selection }), Answer::Cleared);
    thread::sleep(Duration::from_millis(30));
    assert_eq!(commands(&w).len(), 6);
    s.stop(); finish(&mut s, &w); assert_eq!(s.phase(), Phase::Closed);
}
#[test]
fn handshake_timeout_requires_no_caller_polling() {
    let (mut s, w) = start(vec![], vec![], Duration::from_millis(500));
    wait(|| s.phase() == Phase::TimedOut);
    finish(&mut s, &w);
    assert_eq!(commands(&w), vec![Command::Hello]);
    assert_eq!(s.submit(Operation::List), Err(AccessError::Closed));
}
#[test]
fn uncertain_control_is_not_replayed_after_timeout() {
    let (mut s, w) = start(initial(), vec![], Duration::from_secs(1));
    wait(|| s.phase() == Phase::Ready);
    let selection = selected(&mut s);
    s.submit(Operation::Control { selection, command: Control::Next }).unwrap();
    wait(|| s.phase() == Phase::TimedOut);
    finish(&mut s, &w);
    assert_eq!(commands(&w).len(), 5);
    assert_eq!(commands(&w)[4], Command::Control { selection: 3, command: Control::Next });
    assert_eq!(s.submit(Operation::Control { selection, command: Control::Next }), Err(AccessError::Closed));
    assert!(matches!(s.poll(), Err(AccessError::Closed)));
}
#[test]
fn stop_unblocks_pending_handshake_and_is_idempotent() {
    let (mut s, w) = start(vec![], vec![], Duration::from_secs(10));
    wait(|| !w.sent.lock().unwrap().is_empty());
    s.stop(); s.stop();
    finish(&mut s, &w);
    assert_eq!(s.phase(), Phase::Closed);
    assert_eq!(commands(&w), vec![Command::Hello]);
}
#[test]
fn diagnostic_flood_is_terminal_with_bounded_storage() {
    let (mut s, w) = start(vec![Response::Ready], vec![7; 64 * 1024 + 1], Duration::from_secs(2));
    wait(|| s.phase() == Phase::Diagnostics);
    finish(&mut s, &w); assert_eq!(s.phase(), Phase::Diagnostics);
    assert_eq!(s.submit(Operation::List), Err(AccessError::Closed));
}
#[test]
fn recoverable_remote_error_does_not_authorize_another_control() {
    let mut rows = initial();
    rows.extend([Response::Error(Fault::Contract(ProbeError::SessionGone)), Response::Listed(vec![])]);
    let (mut s, w) = start(rows, vec![], Duration::from_secs(2));
    wait(|| s.phase() == Phase::Ready);
    let selection = selected(&mut s);
    s.submit(Operation::Control { selection, command: Control::Next }).unwrap();
    let mut reply = None;
    wait(|| { reply = s.poll().unwrap(); reply.is_some() });
    assert!(reply.unwrap().result.is_err());
    s.submit(Operation::Control { selection, command: Control::Next }).unwrap();
    let mut reply = None;
    wait(|| { reply = s.poll().unwrap(); reply.is_some() });
    assert!(reply.unwrap().result.is_err());
    assert!(matches!(answer(&mut s, Operation::List), Answer::Listed(_, names) if names.is_empty()));
    s.stop(); finish(&mut s, &w);
    assert_eq!(commands(&w).iter().filter(|c| matches!(c, Command::Control { .. })).count(), 1);
}
