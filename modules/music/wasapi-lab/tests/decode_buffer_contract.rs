use akula_music::TrackKey;
use akula_music::playback::{Event, Player, Ticket, Track};
use akula_music::playback::pcm::Format;
use akula_music_wasapi_lab::decode_buffer::{BlockError, DecodedBlock, MAX_DECODE_BYTES};
use akula_music_wasapi_lab::pump::{Pump, Transfer};
use std::num::NonZeroU64;

fn load() -> (Player, Ticket) {
    let mut p = Player::new(NonZeroU64::new(1).unwrap());
    let track = Track::new(TrackKey::new("mock", "track").unwrap(), 180_000).unwrap();
    let t = p.replace(vec![track], 0).unwrap().ticket();
    (p, t)
}

fn bytes(samples: &[i16]) -> Vec<u8> {
    samples.iter().flat_map(|x| x.to_le_bytes()).collect()
}

#[test]
fn signed_little_endian_and_stereo_order() {
    let (_, t) = load();
    let mut b = DecodedBlock::new(Format::new(48_000, 2).unwrap(), t).unwrap();
    let values = [i16::MIN, i16::MAX, -1, 0, 1, -32760];
    b.load_bytes(t, &bytes(&values)).unwrap();
    assert_eq!(b.samples(), values.as_slice());
    assert_eq!(b.pending_frames(), 3);
    assert_eq!(b.load_bytes(t, &[]), Err(BlockError::Busy));
}

#[test]
fn rejects_partial_frames_and_oversized_blocks() {
    let (_, t) = load();
    let mut b = DecodedBlock::new(Format::new(48_000, 2).unwrap(), t).unwrap();
    assert_eq!(b.load_bytes(t, &[1,2,3]), Err(BlockError::Misaligned));
    assert_eq!(b.load_bytes(t, &[1,2]), Err(BlockError::Misaligned));
    assert_eq!(b.load_bytes(t, &vec![0; MAX_DECODE_BYTES + 4]), Err(BlockError::Oversize));
    assert_eq!(b.pending_frames(), 0);
    b.load_bytes(t, &vec![0; MAX_DECODE_BYTES]).unwrap();
    assert_eq!(b.pending_frames(), MAX_DECODE_BYTES / 4);
}

#[test]
fn partial_push_retains_exact_suffix_across_backpressure() {
    let (_, t) = load();
    let f = Format::new(8_000, 1).unwrap();
    let mut b = DecodedBlock::new(f, t).unwrap();
    let mut p = Pump::new(f, t, 1).unwrap();
    let values: Vec<i16> = (-10..10).collect();
    b.load_bytes(t, &bytes(&values)).unwrap();
    assert_eq!(b.feed(t, &mut p).unwrap(), 8);
    assert_eq!(b.samples(), &values[8..]);
    assert_eq!(b.feed(t, &mut p).unwrap(), 0);
    assert_eq!(p.transfer(t, 8, |pcm| { assert_eq!(pcm, &values[..8]); Ok::<_, ()>(()) }), Ok(Transfer::Submitted(8)));
    assert_eq!(b.feed(t, &mut p).unwrap(), 8);
    assert_eq!(p.transfer(t, 8, |pcm| { assert_eq!(pcm, &values[8..16]); Ok::<_, ()>(()) }), Ok(Transfer::Submitted(8)));
    assert_eq!(b.feed(t, &mut p).unwrap(), 4);
    assert_eq!(p.transfer(t, 8, |pcm| { assert_eq!(pcm, &values[16..]); Ok::<_, ()>(()) }), Ok(Transfer::Submitted(4)));
    assert_eq!(b.pending_frames(), 0);
    b.load_bytes(t, &bytes(&[42])).unwrap();
    assert_eq!(b.samples(), &[42]);
}

#[test]
fn mismatch_and_stale_tickets_preserve_data() {
    let (mut player, t) = load();
    let f = Format::new(48_000, 2).unwrap();
    let mut b = DecodedBlock::new(f, t).unwrap();
    b.load_bytes(t, &bytes(&[1,2])).unwrap();
    let mut wrong = Pump::new(Format::new(44_100, 2).unwrap(), t, 250).unwrap();
    assert_eq!(b.feed(t, &mut wrong), Err(BlockError::FormatMismatch));
    let ready = player.receive(t, Event::Ready).unwrap().unwrap().ticket();
    let mut p = Pump::new(f, t, 250).unwrap();
    p.retag(ready).unwrap();
    assert_eq!(b.feed(ready, &mut p), Err(BlockError::StaleTicket));
    assert!(matches!(b.feed(t, &mut p), Err(BlockError::Pump(_))));
    assert_eq!(b.samples(), &[1,2]);
    b.retag(ready).unwrap();
    assert_eq!(b.feed(ready, &mut p), Ok(1));
}

#[test]
fn retag_rejects_repeated_revision_and_different_session() {
    let (mut p, t) = load();
    let mut b = DecodedBlock::new(Format::new(48_000, 1).unwrap(), t).unwrap();
    assert_eq!(b.retag(t), Err(BlockError::StaleTicket));
    let stop = p.stop().unwrap().ticket();
    assert_eq!(b.retag(stop), Err(BlockError::StaleTicket));
}

#[test]
fn failed_feed_after_eof_does_not_discard_source() {
    let (_, t) = load();
    let f = Format::new(48_000, 1).unwrap();
    let mut b = DecodedBlock::new(f, t).unwrap();
    b.load_bytes(t, &bytes(&[-9,9])).unwrap();
    let mut p = Pump::new(f, t, 250).unwrap();
    p.end_input(t).unwrap();
    assert!(matches!(b.feed(t, &mut p), Err(BlockError::Pump(_))));
    assert_eq!(b.samples(), &[-9,9]);
}
