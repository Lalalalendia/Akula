use akula_music::TrackKey;
use akula_music::playback::{Event, Player, Ticket, Track};
use akula_music::playback::pcm::Format;
use akula_music_wasapi_lab::pump::{Pump, PumpError, Transfer, TransferError, MAX_PACKET_BYTES};
use std::num::NonZeroU64;

fn load() -> (Player, Ticket) {
    let mut p = Player::new(NonZeroU64::new(1).unwrap());
    let track = Track::new(TrackKey::new("mock", "track").unwrap(), 180_000).unwrap();
    let t = p.replace(vec![track], 0).unwrap().ticket();
    (p, t)
}

#[test]
fn retry_retains_identical_packet_and_order() {
    let (_, t) = load();
    let mut pump = Pump::new(Format::new(48_000, 2).unwrap(), t, 250).unwrap();
    pump.push(t, &[1,2,3,4,5,6,7,8]).unwrap();
    assert_eq!(pump.transfer(t, 3, |p| { assert_eq!(p, &[1,2,3,4,5,6]); Err("busy") }), Err(TransferError::Sink("busy")));
    assert_eq!(pump.queued_frames(), 4);
    assert_eq!(pump.transfer::<()>(t, 2, |_| panic!("must not submit partial staged packet")), Ok(Transfer::Blocked));
    pump.push(t, &[9,10]).unwrap();
    assert_eq!(pump.transfer(t, 3, |p| { assert_eq!(p, &[1,2,3,4,5,6]); Ok::<_, ()>(()) }), Ok(Transfer::Submitted(3)));
    assert_eq!(pump.transfer(t, 8, |p| { assert_eq!(p, &[7,8,9,10]); Ok::<_, ()>(()) }), Ok(Transfer::Submitted(2)));
    assert_eq!(pump.queued_frames(), 0);
}

#[test]
fn one_bounded_packet_per_step() {
    let (_, t) = load();
    let f = Format::new(48_000, 2).unwrap();
    let mut pump = Pump::new(f, t, 250).unwrap();
    assert_eq!(pump.packet_frames(), 960);
    let pcm = vec![3; 48_000];
    assert_eq!(pump.push(t, &pcm).unwrap(), 12_000);
    let max = pump.packet_frames();
    assert_eq!(pump.transfer(t, usize::MAX, |p| { assert_eq!(p.len(), 2 * max); Ok::<_, ()>(()) }), Ok(Transfer::Submitted(max)));
    assert_eq!(pump.queued_frames(), 12_000 - max);
    let f = Format::new(384_000, 8).unwrap();
    let pump = Pump::new(f, t, 250).unwrap();
    assert!(pump.packet_frames() * 8 * 2 <= MAX_PACKET_BYTES);
}

#[test]
fn starvation_and_eof_never_generate_fake_audio() {
    let (_, t) = load();
    let mut pump = Pump::new(Format::new(8_000, 1).unwrap(), t, 250).unwrap();
    assert_eq!(pump.transfer::<()>(t, 8, |_| panic!()), Ok(Transfer::NeedInput));
    pump.push(t, &[1,2,3]).unwrap();
    pump.end_input(t).unwrap();
    assert_eq!(pump.push(t, &[4]), Err(PumpError::InputEnded));
    assert_eq!(pump.transfer::<()>(t, 0, |_| panic!()), Ok(Transfer::Blocked));
    assert_eq!(pump.transfer(t, 8, |p| { assert_eq!(p, &[1,2,3]); Ok::<_, ()>(()) }), Ok(Transfer::Submitted(3)));
    assert_eq!(pump.transfer::<()>(t, 8, |_| panic!()), Ok(Transfer::InputDrained));
}

#[test]
fn pause_retag_preserves_pending_packet_and_fences_old_input() {
    let (mut p, t) = load();
    let mut pump = Pump::new(Format::new(48_000, 1).unwrap(), t, 250).unwrap();
    pump.push(t, &[1,2,3]).unwrap();
    assert_eq!(pump.transfer(t, 2, |_| Err(1)), Err(TransferError::Sink(1)));
    pump.end_input(t).unwrap();
    let ready = p.receive(t, Event::Ready).unwrap().unwrap().ticket();
    pump.retag(ready).unwrap();
    assert_eq!(pump.end_input(t), Err(PumpError::StaleTicket));
    assert_eq!(pump.transfer::<()>(t, 8, |_| panic!()), Err(TransferError::Pump(PumpError::StaleTicket)));
    assert_eq!(pump.transfer(ready, 8, |p| { assert_eq!(p, &[1,2]); Ok::<_, ()>(()) }), Ok(Transfer::Submitted(2)));
    assert_eq!(pump.transfer(ready, 8, |p| { assert_eq!(p, &[3]); Ok::<_, ()>(()) }), Ok(Transfer::Submitted(1)));
    assert_eq!(pump.transfer::<()>(ready, 8, |_| panic!()), Ok(Transfer::InputDrained));
}

#[test]
fn seek_discards_staged_and_ring_and_reopens_input() {
    let (mut p, t) = load();
    let mut pump = Pump::new(Format::new(48_000, 1).unwrap(), t, 250).unwrap();
    let ready = p.receive(t, Event::Ready).unwrap().unwrap().ticket();
    pump.retag(ready).unwrap();
    pump.push(ready, &[1,2,3,4]).unwrap();
    assert!(pump.transfer(ready, 2, |_| Err(1)).is_err());
    pump.end_input(ready).unwrap();
    let seek = p.seek(10_000).unwrap().ticket();
    pump.reset(seek).unwrap();
    assert_eq!(pump.queued_frames(), 0);
    assert_eq!(pump.push(ready, &[9]), Err(PumpError::StaleTicket));
    pump.push(seek, &[5,6]).unwrap();
    assert_eq!(pump.transfer(seek, 8, |p| { assert_eq!(p, &[5,6]); Ok::<_, ()>(()) }), Ok(Transfer::Submitted(2)));
}

#[test]
fn reset_requires_same_session_and_new_revision() {
    let (mut p, t) = load();
    let mut pump = Pump::new(Format::new(48_000, 1).unwrap(), t, 250).unwrap();
    assert_eq!(pump.reset(t), Err(PumpError::StaleTicket));
    let stop = p.stop().unwrap().ticket();
    assert_eq!(pump.reset(stop), Err(PumpError::StaleTicket));
}

#[test]
fn alignment_error_does_not_consume_buffer_capacity() {
    let (_, t) = load();
    let mut pump = Pump::new(Format::new(48_000, 2).unwrap(), t, 1).unwrap();
    assert!(pump.push(t, &[1,2,3]).is_err());
    assert_eq!(pump.queued_frames(), 0);
    assert_eq!(pump.push(t, &[0;96]).unwrap(), 48);
    assert_eq!(pump.push(t, &[1,2]).unwrap(), 0);
}
