use akula_music::external::{
    Capabilities, Control, MediaStatus, ProbeError,
    ipc::{self as wire, Command, Fault, Reply, Response, client::{Client, ClientError}},
};
use std::io::{self, Write};

fn status(source: &str) -> MediaStatus {
    MediaStatus {
        source: source.into(), title: "track".into(), artist: "".into(), album: "".into(),
        playback: "paused", position_ticks: 0, min_seek_ticks: 0, max_seek_ticks: 10_000_000, track_timing:None, artwork:None,modes:Default::default(),
        capabilities: Capabilities { next: true, ..Capabilities::default() },
    }
}
fn frames(rows: &[(u64, Response)]) -> Vec<u8> {
    let mut bytes = Vec::new();
    for (id, response) in rows {
        wire::write_reply(&mut bytes, &Reply { id: *id, response: response.clone() }).unwrap();
    }
    bytes
}
fn normal() -> Vec<(u64, Response)> {
    vec![(1, Response::Ready), (2, Response::Listed(vec!["same".into(), "same".into()])),
        (3, Response::Selected(status("app-1")))]
}
fn sent(bytes: &[u8]) -> Vec<wire::Request> {
    let mut rest = bytes;
    let mut out = Vec::new();
    while let Some(r) = wire::read_request(&mut rest).unwrap() { out.push(r); }
    out
}

#[test]
fn explicit_confirmation_and_exact_revision_over_wire() {
    let mut rows = normal();
    rows.extend([(4, Response::Confirmed), (5, Response::Accepted(false)),
        (6, Response::Status(status("app-1"))), (7, Response::Cleared)]);
    let data = frames(&rows); let mut out = Vec::new();
    {
        let mut c = Client::connect(data.as_slice(), &mut out).unwrap();
        let (listing, names) = c.list().unwrap(); assert_eq!(names.len(), 2);
        let (selection, selected) = c.select(listing, 1).unwrap();
        assert_eq!(selected.source, "app-1");
        c.confirm(selection).unwrap();
        assert!(!c.control(selection, Control::Next).unwrap());
        assert_eq!(c.status(selection).unwrap(), selected);
        c.clear(selection).unwrap();
        assert!(matches!(c.control(selection, Control::Next), Err(ClientError::Stale)));
    }
    let commands = sent(&out);
    assert_eq!(commands.iter().map(|r| r.id).collect::<Vec<_>>(), (1..=7).collect::<Vec<_>>());
    assert_eq!(commands.iter().map(|r| r.command).collect::<Vec<_>>(), vec![
        Command::Hello, Command::List, Command::Select { listing: 2, index: 1 },
        Command::Confirm { selection: 3 }, Command::Control { selection: 3, command: Control::Next },
        Command::Status { selection: 3 }, Command::Clear { selection: 3 },
    ]);
}

#[test]
fn unconfirmed_control_sends_nothing_and_revokes_selection() {
    let data = frames(&normal()); let mut out = Vec::new();
    {
        let mut c = Client::connect(data.as_slice(), &mut out).unwrap();
        let (listing, _) = c.list().unwrap(); let (s, _) = c.select(listing, 1).unwrap();
        assert!(matches!(c.control(s, Control::Next), Err(ClientError::Unconfirmed)));
        assert!(matches!(c.confirm(s), Err(ClientError::Stale)));
        assert!(matches!(c.select(listing, 0), Err(ClientError::Stale)));
    }
    assert_eq!(sent(&out).len(), 3);
}

#[test]
fn revision_cannot_cross_connection_even_with_identical_wire_ids() {
    let data = frames(&normal()); let mut a_out = Vec::new(); let mut b_out = Vec::new();
    {
        let mut a = Client::connect(data.as_slice(), &mut a_out).unwrap();
        let mut b = Client::connect(data.as_slice(), &mut b_out).unwrap();
        let (al, _) = a.list().unwrap(); let (a_sel, _) = a.select(al, 0).unwrap();
        let (bl, _) = b.list().unwrap(); let (b_sel, _) = b.select(bl, 0).unwrap();
        assert_ne!(a_sel, b_sel);
        assert!(matches!(b.confirm(a_sel), Err(ClientError::Stale)));
        assert!(matches!(b.confirm(b_sel), Err(ClientError::Stale)));
        assert!(matches!(b.select(al, 0), Err(ClientError::Stale)));
    }
    assert_eq!(sent(&a_out).len(), 3); assert_eq!(sent(&b_out).len(), 3);
}

#[test]
fn relist_or_out_of_range_index_invalidates_prior_state_without_sending() {
    let mut rows = normal();
    rows.push((4, Response::Listed(vec!["new".into()])));
    let data = frames(&rows); let mut out = Vec::new();
    {
        let mut c = Client::connect(data.as_slice(), &mut out).unwrap();
        let (old, _) = c.list().unwrap(); let (s, _) = c.select(old, 0).unwrap();
        let (new, _) = c.list().unwrap();
        assert!(matches!(c.select(new, usize::MAX), Err(ClientError::Stale)));
        assert!(matches!(c.select(old, 0), Err(ClientError::Stale)));
        assert!(matches!(c.confirm(s), Err(ClientError::Stale)));
    }
    assert_eq!(sent(&out).len(), 4);
}

#[test]
fn changed_source_revokes_approval() {
    let mut rows = normal();
    rows.extend([(4, Response::Confirmed), (5, Response::Status(status("other-app")))]);
    let data = frames(&rows); let mut out = Vec::new();
    {
        let mut c = Client::connect(data.as_slice(), &mut out).unwrap();
        let (l, _) = c.list().unwrap(); let (s, _) = c.select(l, 1).unwrap();
        c.confirm(s).unwrap();
        assert!(matches!(c.status(s), Err(ClientError::Stale)));
        assert!(matches!(c.control(s, Control::Next), Err(ClientError::Stale)));
    }
    assert_eq!(sent(&out).len(), 5);
}

#[test]
fn remote_contract_error_requires_new_listing_and_approval() {
    let mut rows = normal();
    rows.extend([(4, Response::Confirmed), (5, Response::Error(Fault::Contract(ProbeError::SessionGone))),
        (6, Response::Listed(vec!["new".into()])), (7, Response::Selected(status("new-app"))),
        (8, Response::Confirmed), (9, Response::Accepted(true))]);
    let data = frames(&rows); let mut out = Vec::new();
    {
        let mut c = Client::connect(data.as_slice(), &mut out).unwrap();
        let (l, _) = c.list().unwrap(); let (s, _) = c.select(l, 1).unwrap(); c.confirm(s).unwrap();
        assert!(matches!(c.control(s, Control::Next), Err(ClientError::Remote(Fault::Contract(ProbeError::SessionGone)))));
        assert!(matches!(c.control(s, Control::Next), Err(ClientError::Stale)));
        let (l2, _) = c.list().unwrap(); let (s2, _) = c.select(l2, 0).unwrap();
        c.confirm(s2).unwrap(); assert!(c.control(s2, Control::Next).unwrap());
    }
    assert_eq!(sent(&out).len(), 9);
}

#[test]
fn native_failure_is_terminal() {
    let data = frames(&[(1, Response::Ready), (2, Response::Error(Fault::Native))]);
    let mut out = Vec::new();
    {
        let mut c = Client::connect(data.as_slice(), &mut out).unwrap();
        assert!(matches!(c.list(), Err(ClientError::Remote(Fault::Native))));
        assert!(c.is_closed()); assert!(matches!(c.list(), Err(ClientError::Closed)));
    }
    assert_eq!(sent(&out).len(), 2);
}

#[test]
fn wrong_reply_id_or_kind_is_terminal_including_handshake() {
    for reply in [(2, Response::Ready), (1, Response::Cleared)] {
        let data = frames(&[reply]); let mut out = Vec::new();
        assert!(matches!(Client::connect(data.as_slice(), &mut out), Err(ClientError::Protocol)));
        assert_eq!(sent(&out).len(), 1);
    }
    for reply in [(99, Response::Listed(vec![])), (2, Response::Accepted(true))] {
        let data = frames(&[(1, Response::Ready), reply]); let mut out = Vec::new();
        {
            let mut c = Client::connect(data.as_slice(), &mut out).unwrap();
            assert!(matches!(c.list(), Err(ClientError::Protocol)));
            assert!(c.is_closed()); assert!(matches!(c.list(), Err(ClientError::Closed)));
        }
        assert_eq!(sent(&out).len(), 2);
    }
}

#[test]
fn lost_or_truncated_control_reply_is_never_replayed() {
    let mut rows = normal(); rows.push((4, Response::Confirmed));
    let prefix = frames(&rows);
    let response = frames(&[(5, Response::Accepted(true))]);
    for n in 0..response.len() {
        let mut data = prefix.clone(); data.extend_from_slice(&response[..n]);
        let mut out = Vec::new();
        {
            let mut c = Client::connect(data.as_slice(), &mut out).unwrap();
            let (l, _) = c.list().unwrap(); let (s, _) = c.select(l, 1).unwrap(); c.confirm(s).unwrap();
            assert!(matches!(c.control(s, Control::Next), Err(ClientError::Transport(_))));
            assert!(matches!(c.control(s, Control::Next), Err(ClientError::Closed)));
            assert!(matches!(c.list(), Err(ClientError::Closed)));
        }
        let commands = sent(&out);
        assert_eq!(commands.len(), 5);
        assert_eq!(commands[4].command, Command::Control { selection: 3, command: Control::Next });
    }
}

#[test]
fn failed_write_or_flush_is_never_retried() {
    #[derive(Default)]
    struct Sink { frames: usize, writes_after_limit: usize }
    impl Write for Sink {
        fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
            if self.frames >= 1 { self.writes_after_limit += 1; }
            Ok(bytes.len())
        }
        fn flush(&mut self) -> io::Result<()> {
            if self.frames >= 1 { return Err(io::Error::new(io::ErrorKind::BrokenPipe, "closed")); }
            self.frames += 1; Ok(())
        }
    }
    let data = frames(&[(1, Response::Ready)]);
    let mut sink = Sink::default();
    {
        let mut c = Client::connect(data.as_slice(), &mut sink).unwrap();
        assert!(matches!(c.list(), Err(ClientError::Transport(_))));
        assert!(matches!(c.list(), Err(ClientError::Closed)));
    }
    assert_eq!(sink.writes_after_limit, 2); // header and body, one attempt
}
