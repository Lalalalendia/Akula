use akula_music_wasapi_lab::external::{
    Capabilities, Control, MediaStatus, ProbeError,
    ipc::{self as wire, Command, Request, Response, Fault as WireFault},
    worker::{Backend, Fault, service::serve},
};
use std::{cell::RefCell, io, rc::Rc};

#[derive(Default)]
struct Witness {
    opened: usize, selected: usize, controls: Vec<(usize, Control)>,
    statuses: usize, dropped: usize, fail_control: bool, fail_open: bool,
    mixer_writes:usize,
}
type Shared = Rc<RefCell<Witness>>;
struct Fake { witness: Shared, current: Option<usize> }
impl Drop for Fake {
    fn drop(&mut self) { self.witness.borrow_mut().dropped += 1; }
}
impl Backend for Fake {
    fn list(&mut self) -> Result<Vec<String>, Fault> { Ok(vec!["same-browser".into(), "same-browser".into()]) }
    fn select(&mut self, index: usize) -> Result<MediaStatus, Fault> {
        self.witness.borrow_mut().selected += 1;
        self.current = Some(index);
        self.status()
    }
    fn status(&mut self) -> Result<MediaStatus, Fault> {
        let i = self.current.ok_or(ProbeError::NoSelection)?;
        self.witness.borrow_mut().statuses += 1;
        Ok(MediaStatus { source: format!("app-{i}"), title: "track".into(), artist: "".into(),
            album: "".into(), playback: "paused", position_ticks: 0, min_seek_ticks: 0,
            max_seek_ticks: 10_000_000, track_timing:None, artwork:None,modes:Default::default(), capabilities: Capabilities { next: true, ..Capabilities::default() } })
    }
    fn control(&mut self, command: Control) -> Result<bool, Fault> {
        let i = self.current.ok_or(ProbeError::NoSelection)?;
        let mut w = self.witness.borrow_mut();
        w.controls.push((i, command));
        if w.fail_control { Err(ProbeError::SessionGone.into()) } else { Ok(false) }
    }
    fn clear(&mut self) { self.current = None; }
    fn mixer(&mut self,action:akula_music::volume::channel::Action)->akula_music::volume::channel::Answer {
        use akula_music::volume::{Level,Status,channel::{Action,Answer,Row}};
        let status=Status{level:Level::new(40).unwrap(),muted:false};
        match action {
            Action::List=>Answer::Listed(vec![Row{label:"fixture".into(),pid:Some(10),status:Some(status)}]),
            Action::Select(0)=>Answer::Selected(status),
            Action::Confirm=>Answer::Confirmed(status),
            Action::Status=>Answer::Status(status),
            Action::Set(_)=>{self.witness.borrow_mut().mixer_writes+=1;Answer::Applied(status)}
            Action::Clear=>Answer::Cleared,
            _=>Answer::Unavailable,
        }
    }
}
fn encode(rows: &[(u64, Command)]) -> Vec<u8> {
    let mut bytes = Vec::new();
    for &(id, command) in rows { wire::write_request(&mut bytes, &Request { id, command }).unwrap(); }
    bytes
}
fn run(input: &[u8], witness: Shared) -> (io::Result<()>, Vec<wire::Reply>) {
    let mut out = Vec::new();
    let result = serve(&mut &input[..], &mut out, move || {
        let fail = { let mut w = witness.borrow_mut(); w.opened += 1; w.fail_open };
        if fail { return Err(Fault::Native); }
        Ok(Fake { witness, current: None })
    });
    let mut bytes = out.as_slice();
    let mut replies = Vec::new();
    while let Some(r) = wire::read_reply(&mut bytes).unwrap() { replies.push(r); }
    (result, replies)
}
fn call(rows: &[(u64, Command)], witness: Shared) -> Vec<Response> {
    let (result, replies) = run(&encode(rows), witness);
    result.unwrap();
    assert_eq!(replies.iter().map(|r| r.id).collect::<Vec<_>>(), rows.iter().map(|r| r.0).collect::<Vec<_>>());
    replies.into_iter().map(|r| r.response).collect()
}
const STALE: Response = Response::Error(WireFault::Stale);
fn select(listing: u64, index: u8) -> Command { Command::Select { listing, index } }
fn confirm(selection: u64) -> Command { Command::Confirm { selection } }
fn next(selection: u64) -> Command { Command::Control { selection, command: Control::Next } }

#[test]
fn handshake_and_eof_do_not_open_native_backend() {
    let w = Shared::default();
    let replies = call(&[(1, Command::Hello), (2, next(1)), (3, confirm(2))], w.clone());
    assert_eq!(replies, vec![Response::Ready, STALE, STALE]);
    assert_eq!(w.borrow().opened, 0);
    let (result, replies) = run(&[], w.clone());
    result.unwrap(); assert!(replies.is_empty());
    assert_eq!(w.borrow().opened, 0);
}

#[test]
fn require_confirmation_for_exact_selection() {
    let w = Shared::default();
    let rows = [(1, Command::Hello), (2, Command::List), (3, select(2, 0)), (4, next(3)),
        (5, confirm(3)), (6, select(2, 1)), (7, confirm(6)), (8, next(6)),
        (9, Command::Status { selection: 6 }), (10, Command::Clear { selection: 6 }), (11, next(6))];
    let r = call(&rows, w.clone());
    assert_eq!(r[3], STALE); assert_eq!(r[4], STALE); assert_eq!(r[6], Response::Confirmed);
    assert_eq!(r[7], Response::Accepted(false)); assert!(matches!(r[8], Response::Status(_)));
    assert_eq!(r[9], Response::Cleared); assert_eq!(r[10], STALE);
    let w = w.borrow();
    assert_eq!(w.controls, vec![(1, Control::Next)]);
    assert_eq!((w.opened, w.selected, w.statuses, w.dropped), (1, 2, 3, 1));
}

#[test]
fn relist_and_stale_or_invalid_selection_revoke_control() {
    let w = Shared::default();
    let r = call(&[(1, Command::Hello), (2, Command::List), (3, select(2, 0)), (4, confirm(3)),
        (5, Command::List), (6, next(3)), (7, select(2, 1)), (8, select(5, 1)),
        (9, confirm(8)), (10, select(5, 64)), (11, confirm(8)), (12, next(8))], w.clone());
    assert_eq!(r[5], STALE); assert_eq!(r[6], STALE); assert_eq!(r[8], Response::Confirmed);
    assert_eq!(r[9], Response::Error(WireFault::Contract(ProbeError::InvalidSelection)));
    assert_eq!(r[10], STALE); assert_eq!(r[11], STALE);
    assert!(w.borrow().controls.is_empty());
}

#[test]
fn backend_error_revokes_and_never_retries() {
    let w = Shared::default(); w.borrow_mut().fail_control = true;
    let r = call(&[(1, Command::Hello), (2, Command::List), (3, select(2, 0)), (4, confirm(3)),
        (5, next(3)), (6, next(3)), (7, confirm(3))], w.clone());
    assert_eq!(r[4], Response::Error(WireFault::Contract(ProbeError::SessionGone)));
    assert_eq!(r[5], STALE); assert_eq!(r[6], STALE);
    assert_eq!(w.borrow().controls, vec![(0, Control::Next)]);
}

#[test]
fn replay_or_regressing_id_terminates_without_a_second_command() {
    for replay_id in [4, 5] {
        let w = Shared::default();
        let data = encode(&[(1, Command::Hello), (2, Command::List), (3, select(2, 0)),
            (4, confirm(3)), (5, next(3)), (replay_id, next(3)), (6, next(3))]);
        let (result, replies) = run(&data, w.clone());
        assert_eq!(result.unwrap_err().kind(), io::ErrorKind::InvalidData);
        assert_eq!(replies.len(), 5);
        assert_eq!(w.borrow().controls, vec![(0, Control::Next)]);
        assert_eq!(w.borrow().dropped, 1);
    }
}

#[test]
fn malformed_or_wrong_handshake_is_fatal_without_opening_backend() {
    let mut wrong_version = encode(&[(1, Command::Hello)]); assert_eq!(&wrong_version[..4], b"AKM5"); wrong_version[3] = b'4';
    let mut truncated = encode(&[(1, Command::Hello)]); truncated.pop();
    for data in [wrong_version, truncated, encode(&[(1, Command::List)]),
        encode(&[(1, Command::Hello), (2, Command::Hello), (3, Command::List)])] {
        let w = Shared::default();
        let (result, _) = run(&data, w.clone());
        assert!(result.is_err()); assert_eq!(w.borrow().opened, 0);
    }
}

#[test]
fn startup_failure_replies_once_and_closes() {
    let w = Shared::default(); w.borrow_mut().fail_open = true;
    let (result, replies) = run(&encode(&[(1, Command::Hello), (2, Command::List), (3, Command::List)]), w.clone());
    assert!(result.is_err()); assert_eq!(replies.len(), 2);
    assert_eq!(replies[1].response, Response::Error(WireFault::Native));
    assert_eq!(w.borrow().opened, 1);
}

#[test]
fn broken_reply_pipe_is_terminal_after_one_attempt() {
    struct FailAfter { frames: usize }
    impl io::Write for FailAfter {
        fn write(&mut self, b: &[u8]) -> io::Result<usize> {
            if self.frames >= 4 { return Err(io::Error::new(io::ErrorKind::BrokenPipe, "closed")); }
            Ok(b.len())
        }
        fn flush(&mut self) -> io::Result<()> { self.frames += 1; Ok(()) }
    }
    let w = Shared::default(); let owned = w.clone();
    let data = encode(&[(1, Command::Hello), (2, Command::List), (3, select(2, 0)), (4, confirm(3)),
        (5, next(3)), (6, next(3))]);
    let result = serve(&mut data.as_slice(), &mut FailAfter { frames: 0 }, move ||
        Ok(Fake { witness: owned, current: None }));
    assert_eq!(result.unwrap_err().kind(), io::ErrorKind::BrokenPipe);
    assert_eq!(w.borrow().controls, vec![(0, Control::Next)]);
    assert_eq!(w.borrow().dropped, 1);
}

#[test]
fn extended_commands_use_same_confirmation_and_replay_fences() {
    use akula_music_wasapi_lab::external::modes::{ModeRequest,RepeatMode};
    let command=Control::Mode(ModeRequest::Repeat(RepeatMode::Track));
    let mode=|selection|Command::Control{selection,command};
    let w=Shared::default();
    let replies=call(&[(1,Command::Hello),(2,Command::List),(3,select(2,0)),
        (4,confirm(3)),(5,mode(3)),(6,Command::List),(7,mode(3))],w.clone());
    assert_eq!(replies[4],Response::Accepted(false));
    assert_eq!(replies[6],STALE);
    assert_eq!(w.borrow().controls,vec![(0,command)]);
}

#[test]
fn mixer_confirmation_and_stale_revisions_are_independent_of_media_controls() {
    use akula_music::volume::{Request as Change,channel::{Command as M,Answer}};
    let set=|selection|Command::Mixer(M::Set{selection,request:Change::Mute(true)});
    let mixer=Command::Mixer;
    let w=Shared::default();
    let r=call(&[(1,Command::Hello),(2,Command::List),(3,select(2,0)),(4,confirm(3)),
        (5,mixer(M::List)),(6,mixer(M::Select{listing:5,index:0})),(7,set(6)),(8,next(3)),
        (9,mixer(M::List)),(10,mixer(M::Select{listing:9,index:0})),(11,mixer(M::Confirm{selection:10})),
        (12,set(10)),(13,mixer(M::Clear)),(14,set(10)),(15,next(3))],w.clone());
    assert_eq!(r[6],Response::Mixer(Answer::Unavailable));
    assert_eq!(r[7],Response::Accepted(false));
    assert!(matches!(r[11],Response::Mixer(Answer::Applied(_))));
    assert_eq!(r[13],Response::Mixer(Answer::Unavailable));
    assert_eq!(r[14],Response::Accepted(false));
    assert_eq!(w.borrow().mixer_writes,1);
    assert_eq!(w.borrow().controls,vec![(0,Control::Next),(0,Control::Next)]);
}

#[test]
fn replayed_mixer_write_terminates_without_a_second_mutation() {
    use akula_music::volume::{Request as Change,channel::Command as M};
    let set=Command::Mixer(M::Set{selection:3,request:Change::Mute(true)});
    let w=Shared::default();
    let data=encode(&[(1,Command::Hello),(2,Command::Mixer(M::List)),
        (3,Command::Mixer(M::Select{listing:2,index:0})),(4,Command::Mixer(M::Confirm{selection:3})),
        (5,set),(5,set),(6,set)]);
    let (result,replies)=run(&data,w.clone());
    assert_eq!(result.unwrap_err().kind(),io::ErrorKind::InvalidData);
    assert_eq!(replies.len(),5);
    assert_eq!(w.borrow().mixer_writes,1);
}
