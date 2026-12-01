use akula_music::external::{Capabilities, Control, MediaStatus, ProbeError, MAX_SESSIONS, ipc::*};
use std::io::{self, Cursor, Read};

fn status() -> MediaStatus {
    MediaStatus {
        source: "player".into(), title: "Трек 🎵".into(), artist: "artist".into(), album: "".into(),
        playback: "playing", position_ticks: 12, min_seek_ticks: 0, max_seek_ticks: 100, track_timing:akula_music::external::TrackTiming::new(1,120), artwork:None,modes:Default::default(),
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
        Command::Control { selection: 2, command: Control::Mode(akula_music::external::modes::ModeRequest::Shuffle(false)) },
        Command::Control { selection: 2, command: Control::Mode(akula_music::external::modes::ModeRequest::Shuffle(true)) },
        Command::Control { selection: 2, command: Control::Mode(akula_music::external::modes::ModeRequest::Repeat(akula_music::external::modes::RepeatMode::Off)) },
        Command::Control { selection: 2, command: Control::Mode(akula_music::external::modes::ModeRequest::Repeat(akula_music::external::modes::RepeatMode::Track)) },
        Command::Control { selection: 2, command: Control::Mode(akula_music::external::modes::ModeRequest::Repeat(akula_music::external::modes::RepeatMode::List)) },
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

#[test]
fn media_item_timing_is_distinct_from_seek_bounds_and_old_frames_fail_closed() {
    use akula_music::external::TrackTiming;
    let s=status();
    assert_eq!(s.track_timing.unwrap().bounds(),(1,120));
    assert_eq!(s.track_timing.unwrap().progress(12),Some((11,119)));
    assert_eq!(s.max_seek_ticks,100);
    let mut missing=s.clone();missing.track_timing=None;
    assert_eq!(read_reply(&mut reply_bytes(Response::Status(missing.clone())).as_slice()).unwrap().unwrap().response,Response::Status(missing));
    let bytes=reply_bytes(Response::Status(s));
    assert_eq!(&bytes[..4],b"AKM5");
    let mut old=bytes.clone();old[3]=b'4';assert!(read_reply(&mut old.as_slice()).is_err());
    let mut old_request=request_bytes(Command::Hello);old_request[3]=b'4';assert!(read_request(&mut old_request.as_slice()).is_err());
    let n=bytes.len();
    let mut reversed=bytes.clone();reversed[n-21..n-13].copy_from_slice(&121_i64.to_le_bytes());
    assert!(read_reply(&mut reversed.as_slice()).is_err());
    let mut negative=bytes.clone();negative[n-21..n-13].copy_from_slice(&(-1_i64).to_le_bytes());
    assert!(read_reply(&mut negative.as_slice()).is_err());
    let t=TrackTiming::new(10,30).unwrap();
    assert_eq!(t.progress(10),Some((0,20)));assert_eq!(t.progress(30),Some((20,20)));
    assert!(t.progress(9).is_none());assert!(t.progress(31).is_none());
    for (a,b) in [(-1,5),(0,0),(2,1),(0,i64::MAX)]{assert!(TrackTiming::new(a,b).is_none());}
}

#[test]
fn artwork_is_bounded_and_roundtrips_without_encoded_images() {
    use akula_music::external::Artwork;
    assert_eq!(Artwork::fit(512,256),Some((128,64)));
    assert_eq!(Artwork::fit(1,2048),Some((1,128)));
    assert_eq!(Artwork::fit(8,16),Some((8,16)));
    assert!(Artwork::fit(2049,10).is_none());
    assert!(Artwork::fit(0,128).is_none());
    assert!(Artwork::new(0,1,vec![]).is_none());
    assert!(Artwork::new(129,1,vec![0;516]).is_none());
    assert!(Artwork::new(1,1,vec![0;3]).is_none());
    let mut s=status();
    let empty=reply_bytes(Response::Status(s.clone()));
    let n=empty.len();
    let mut bad=empty.clone();bad[n-5..n-3].copy_from_slice(&129_u16.to_le_bytes());
    assert!(read_reply(&mut bad.as_slice()).is_err());
    let mut bad=empty.clone();bad[n-5..n-3].copy_from_slice(&1_u16.to_le_bytes());
    assert!(read_reply(&mut bad.as_slice()).is_err());
    s.artwork=Artwork::new(128,128,vec![203;65536]);
    let bytes=reply_bytes(Response::Status(s.clone()));
    assert!(bytes.len()<MAX_PAYLOAD);
    assert_eq!(read_reply(&mut bytes.as_slice()).unwrap().unwrap().response,Response::Status(s));
    for n in [bytes.len()-1,bytes.len()-100,bytes.len()-65536] {
        assert!(read_reply(&mut &bytes[..n]).is_err());
    }
}

#[test]
fn modes_roundtrip_all_states_and_reject_reserved_bits() {
    use akula_music::external::modes::{ModeRequest,PlaybackModes,RepeatMode};
    let mut s=status();
    for shuffle in [None,Some(false),Some(true)] {
        for repeat in [None,Some(RepeatMode::Off),Some(RepeatMode::Track),Some(RepeatMode::List)] {
            for can_shuffle in [false,true] {
                for can_repeat in [false,true] {
                    s.modes=PlaybackModes{shuffle,repeat,can_shuffle,can_repeat};
                    let response=Response::Status(s.clone());
                    let bytes=reply_bytes(response.clone());
                    assert_eq!(read_reply(&mut bytes.as_slice()).unwrap().unwrap().response,response);
                }
            }
        }
    }
    let offset=18+[&s.source,&s.title,&s.artist,&s.album].iter().map(|x|2+x.len()).sum::<usize>()+1;
    let bytes=reply_bytes(Response::Status(s));
    for mask in [3,0x40,0x80,0xff] {
        let mut bad=bytes.clone();bad[offset]=mask;
        assert!(read_reply(&mut bad.as_slice()).is_err());
    }
    let mut bad=request_bytes(Command::Control{selection:2,command:Control::Mode(ModeRequest::Shuffle(true))});
    *bad.last_mut().unwrap()=10;
    assert!(read_request(&mut bad.as_slice()).is_err());
}

#[test]
fn mixer_roundtrip_and_reject_invalid_fields() {
    use akula_music::volume::{Level,Request as Change,Status,channel::{Command as M,Answer,Row}};
    let status=Status{level:Level::new(73).unwrap(),muted:true};
    for command in [M::List,M::Select{listing:2,index:63},M::Confirm{selection:3},
        M::Status{selection:3},M::Set{selection:3,request:Change::Level(status.level)},
        M::Set{selection:3,request:Change::Mute(false)},M::Clear] {
        let wire=Command::Mixer(command);let bytes=request_bytes(wire);
        assert_eq!(read_request(&mut bytes.as_slice()).unwrap().unwrap().command,wire);
        for n in 1..bytes.len(){assert!(read_request(&mut &bytes[..n]).is_err());}
    }
    let row=Row{label:"😀".repeat(512),pid:Some(42),status:Some(status)};
    for answer in [Answer::Listed(vec![]),Answer::Listed(vec![row;64]),
        Answer::Listed(vec![Row{label:"unknown".into(),pid:None,status:None}]),
        Answer::Selected(status),Answer::Confirmed(status),Answer::Status(status),
        Answer::Applied(status),Answer::Cleared,Answer::Unavailable]{
        let response=Response::Mixer(answer);
        let bytes=reply_bytes(response.clone());
        assert_eq!(read_reply(&mut bytes.as_slice()).unwrap().unwrap().response,response);
        assert!(bytes.len()<=MAX_PAYLOAD+17);
        assert!(read_reply(&mut &bytes[..bytes.len()-1]).is_err());
    }
    let mut bad=request_bytes(Command::Mixer(M::Set{selection:3,request:Change::Level(status.level)}));
    *bad.last_mut().unwrap()=101;assert!(read_request(&mut bad.as_slice()).is_err());
    let mut bad=request_bytes(Command::Mixer(M::Set{selection:3,request:Change::Mute(true)}));
    *bad.last_mut().unwrap()=2;assert!(read_request(&mut bad.as_slice()).is_err());
    let mut bad=request_bytes(Command::Mixer(M::Select{listing:2,index:63}));
    *bad.last_mut().unwrap()=64;assert!(read_request(&mut bad.as_slice()).is_err());
    let mut bad=reply_bytes(Response::Mixer(Answer::Applied(status)));
    *bad.last_mut().unwrap()=2;assert!(read_reply(&mut bad.as_slice()).is_err());
    let mut bad=reply_bytes(Response::Mixer(Answer::Listed(vec![])));
    *bad.last_mut().unwrap()=65;assert!(read_reply(&mut bad.as_slice()).is_err());
}
