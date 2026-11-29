use akula_music::external::{Capabilities, Control, MediaStatus, ProbeError, MAX_SESSIONS, ipc::*};
use std::io::{self, Cursor, Read};

fn status() -> MediaStatus {
    MediaStatus {
        source: "player".into(), title: "Трек 🎵".into(), artist: "artist".into(), album: "".into(),
        playback: "playing", position_ticks: 12, min_seek_ticks: 0, max_seek_ticks: 100,
        capabilities: Capabilities { play: true, pause: true, next: false, previous: true, seek: true },
    }
}
fn request_bytes(command: Command) -> Vec<u8> {
    let mut v = Vec::new();
    write_request(&mut v, &Request { id: 8, command }).unwrap();
    v
}
fn reply_bytes(response: Response) -> Vec<u8> {
    let mut v = Vec::new();
    write_reply(&mut v, &Reply { id: 8, response }).unwrap();
    v
}
#[test]
fn roundtrip_all_commands() {
    let commands = [
        Command::List, Command::Select { listing: 1, index: 63 }, Command::Status { selection: 2 },
        Command::Control { selection: 2, command: Control::Play },
        Command::Control { selection: 2, command: Control::Pause },
        Command::Control { selection: 2, command: Control::Next },
        Command::Control { selection: 2, command: Control::Previous },
        Command::Control { selection: 2, command: Control::SeekMs(u64::MAX) },
        Command::Clear { selection: 2 }, Command::Confirm { selection: 2 }, Command::Hello,
    ];
    for command in commands {
        assert_eq!(read_request(&mut request_bytes(command).as_slice()).unwrap(), Some(Request { id: 8, command }));
    }
}
#[test]
fn roundtrip_all_replies_and_max_catalog() {
    let mut responses = vec![
        Response::Listed(vec![]), Response::Listed(vec!["😀".repeat(512); MAX_SESSIONS]),
        Response::Selected(status()), Response::Status(status()), Response::Accepted(true),
        Response::Accepted(false), Response::Cleared, Response::Confirmed, Response::Ready, Response::Error(Fault::Native), Response::Error(Fault::Stale),
    ];
    for e in [ProbeError::TooManySessions, ProbeError::InvalidSelection, ProbeError::NoSelection,
        ProbeError::SessionGone, ProbeError::Unsupported, ProbeError::InvalidSeek] {
        responses.push(Response::Error(Fault::Contract(e)));
    }
    for response in responses {
        assert_eq!(read_reply(&mut reply_bytes(response.clone()).as_slice()).unwrap(), Some(Reply { id: 8, response }));
    }
}
#[test]
fn sequential_frames_and_clean_eof() {
    let mut stream = request_bytes(Command::List);
    write_request(&mut stream, &Request { id: 9, command: Command::Clear { selection: 8 } }).unwrap();
    let mut r = Cursor::new(stream);
    assert_eq!(read_request(&mut r).unwrap().unwrap().id, 8);
    assert_eq!(read_request(&mut r).unwrap().unwrap().id, 9);
    assert_eq!(read_request(&mut r).unwrap(), None);
}
#[test]
fn reject_every_truncated_frame() {
    let request = request_bytes(Command::Control { selection: 3, command: Control::SeekMs(123) });
    let reply = reply_bytes(Response::Selected(status()));
    for n in 1..request.len() { assert!(read_request(&mut &request[..n]).is_err()); }
    for n in 1..reply.len() { assert!(read_reply(&mut &reply[..n]).is_err()); }
}
#[test]
fn reject_bad_header_before_payload_read() {
    let good = request_bytes(Command::List);
    for offset in [0, 3, 4] {
        let mut bad = good.clone(); bad[offset] = 255;
        assert!(read_request(&mut bad.as_slice()).is_err());
    }
    let mut bad = good.clone(); bad[5..13].fill(0);
    assert!(read_request(&mut bad.as_slice()).is_err());
    let mut bad = good.clone(); bad[13..17].copy_from_slice(&((MAX_PAYLOAD + 1) as u32).to_le_bytes());
    assert_eq!(read_request(&mut &bad[..17]).unwrap_err().kind(), io::ErrorKind::InvalidData);
    assert!(read_reply(&mut good.as_slice()).is_err());
}
#[test]
fn reject_bad_tags_revisions_and_trailing_bytes() {
    let mut bad = request_bytes(Command::List); bad[17] = 255;
    assert!(read_request(&mut bad.as_slice()).is_err());
    let mut bad = request_bytes(Command::Status { selection: 2 }); bad[18..26].fill(0);
    assert!(read_request(&mut bad.as_slice()).is_err());
    let mut bad = request_bytes(Command::List); bad[13..17].copy_from_slice(&2u32.to_le_bytes()); bad.push(0);
    assert!(read_request(&mut bad.as_slice()).is_err());
    let mut bad = reply_bytes(Response::Accepted(true)); bad[18] = 2;
    assert!(read_reply(&mut bad.as_slice()).is_err());
}
#[test]
fn reject_oversize_utf8_and_capabilities() {
    let mut v = Vec::new();
    for response in [Response::Listed(vec!["x".into(); MAX_SESSIONS + 1]), Response::Listed(vec!["x".repeat(513)])] {
        assert!(write_reply(&mut v, &Reply { id: 8, response }).is_err());
        assert!(v.is_empty());
    }
    let mut bad = reply_bytes(Response::Listed(vec!["a".into()]));
    *bad.last_mut().unwrap() = 0xff;
    assert!(read_reply(&mut bad.as_slice()).is_err());
    let mut bad = reply_bytes(Response::Listed(vec![])); bad[18] = 65;
    assert!(read_reply(&mut bad.as_slice()).is_err());
    let mut bad = reply_bytes(Response::Status(status())); *bad.last_mut().unwrap() = 32;
    assert!(read_reply(&mut bad.as_slice()).is_err());
    assert!(write_request(&mut v, &Request { id: 0, command: Command::List }).is_err());
    assert!(write_request(&mut v, &Request { id: 1, command: Command::Status { selection: 0 } }).is_err());
}
#[test]
fn fragmented_pipe_reads_work() {
    struct Bytewise<'a>(&'a [u8]);
    impl Read for Bytewise<'_> {
        fn read(&mut self, out: &mut [u8]) -> io::Result<usize> {
            let n = out.len().min(1); self.0.read(&mut out[..n])
        }
    }
    let v = reply_bytes(Response::Status(status()));
    assert_eq!(read_reply(&mut Bytewise(&v)).unwrap().unwrap().response, Response::Status(status()));
}
