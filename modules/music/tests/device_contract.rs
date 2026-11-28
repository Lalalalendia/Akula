use akula_music::TrackKey;
use akula_music::playback::{Event, Player, Ticket, Track};
use akula_music::playback::device::{DeviceError, DeviceLedger, Transition, MAX_RUNS};
use akula_music::playback::pcm::{Format, Pull};
use std::num::NonZeroU64;

fn load() -> (Player, Ticket) {
    let mut p = Player::new(NonZeroU64::new(1).unwrap());
    let track = Track::new(TrackKey::new("mock", "track").unwrap(), 180_000).unwrap();
    let t = p.replace(vec![track], 0).unwrap().ticket();
    (p, t)
}

fn pull(audio_frames: usize, silence_frames: usize) -> Pull {
    Pull { audio_frames, silence_frames }
}

fn running(capacity: usize) -> (Player, Ticket, DeviceLedger) {
    let (mut p, t) = load();
    let mut d = DeviceLedger::new(Format::new(48_000, 2).unwrap(), t, capacity).unwrap();
    let run = p.receive(t, Event::Ready).unwrap().unwrap().ticket();
    d.advance(run, true, Transition::Retain).unwrap();
    (p, run, d)
}

#[test]
fn held_and_capacity_checks_are_nonmutating() {
    let (_, t) = load();
    let format = Format::new(48_000, 2).unwrap();
    assert!(matches!(DeviceLedger::new(format, t, 0), Err(DeviceError::InvalidCapacity)));
    assert!(matches!(DeviceLedger::new(format, t, 96_001), Err(DeviceError::InvalidCapacity)));
    let mut held = DeviceLedger::new(format, t, 8).unwrap();
    assert_eq!(held.record_submission(t, pull(1, 0)), Err(DeviceError::Held));
    let (_, run, mut d) = running(8);
    assert_eq!(d.record_submission(run, pull(7, 2)), Err(DeviceError::Full));
    assert_eq!(d.record_submission(run, pull(usize::MAX, 1)), Err(DeviceError::Full));
    assert_eq!(d.pending_frames(), 0);
    assert_eq!(d.confirmed_audio_frames(), 0);
}

#[test]
fn successful_submission_is_not_a_played_receipt() {
    let (_, t, mut d) = running(16);
    d.check_submission(t, pull(5, 3)).unwrap();
    assert_eq!(d.pending_frames(), 0);
    d.record_submission(t, pull(5, 3)).unwrap();
    assert_eq!(d.confirmed_audio_frames(), 0);
    assert_eq!(d.observe_padding(t, 6), Ok(2));
    assert_eq!(d.observe_padding(t, 6), Ok(0));
    assert_eq!(d.observe_padding(t, 0), Ok(3));
    assert_eq!(d.confirmed_audio_frames(), 5);
}

#[test]
fn underrun_silence_between_submissions_never_counts() {
    let (_, t, mut d) = running(32);
    d.record_submission(t, pull(2, 4)).unwrap();
    d.record_submission(t, pull(3, 1)).unwrap();
    d.record_submission(t, pull(0, 5)).unwrap();
    assert_eq!(d.observe_padding(t, 11), Ok(2));
    assert_eq!(d.observe_padding(t, 8), Ok(1));
    assert_eq!(d.observe_padding(t, 0), Ok(2));
    assert_eq!(d.confirmed_audio_frames(), 5);
}

#[test]
fn invalid_padding_and_stale_ticket_do_not_mutate() {
    let (mut p, t, mut d) = running(16);
    d.record_submission(t, pull(4, 2)).unwrap();
    assert_eq!(d.observe_padding(t, 7), Err(DeviceError::InvalidPadding));
    let paused = p.set_paused(true).unwrap().unwrap().ticket();
    d.advance(paused, false, Transition::Retain).unwrap();
    assert_eq!(d.observe_padding(t, 0), Err(DeviceError::StaleTicket));
    assert_eq!(d.observe_padding(paused, 0), Err(DeviceError::Held));
    assert_eq!(d.observe_padding(paused, 6), Ok(0));
    let run = p.set_paused(false).unwrap().unwrap().ticket();
    d.advance(run, true, Transition::Retain).unwrap();
    assert_eq!(d.observe_padding(run, 0), Ok(4));
}

#[test]
fn reset_discards_unconfirmed_audio_preserves_confirmed_total() {
    let (mut p, t, mut d) = running(16);
    d.record_submission(t, pull(8, 0)).unwrap();
    assert_eq!(d.observe_padding(t, 5), Ok(3));
    let seek = p.seek(10_000).unwrap().ticket();
    d.advance(seek, false, Transition::Reset).unwrap();
    assert_eq!(d.pending_frames(), 0);
    assert_eq!(d.confirmed_audio_frames(), 3);
    assert_eq!(d.observe_padding(t, 0), Err(DeviceError::StaleTicket));
    let run = p.receive(seek, Event::Seeked { position_ms: 10_000 }).unwrap().unwrap().ticket();
    d.advance(run, true, Transition::Retain).unwrap();
    d.record_submission(run, pull(2, 0)).unwrap();
    assert_eq!(d.observe_padding(run, 0), Ok(2));
    assert_eq!(d.confirmed_audio_frames(), 5);
}

#[test]
fn revision_and_session_fences_are_strict() {
    let (mut p, t, mut d) = running(16);
    assert_eq!(d.advance(t, false, Transition::Reset), Err(DeviceError::StaleTicket));
    let stop = p.stop().unwrap().ticket();
    assert_eq!(d.advance(stop, false, Transition::Reset), Err(DeviceError::InvalidTicket));
    let (_, foreign) = load();
    assert_eq!(d.advance(foreign, true, Transition::Retain), Err(DeviceError::StaleTicket));
}

#[test]
fn fragmentation_budget_rejects_without_overwrite_and_recovers() {
    let (_, t, mut d) = running(MAX_RUNS + 2);
    for _ in 0..MAX_RUNS / 2 {
        d.record_submission(t, pull(1, 1)).unwrap();
    }
    assert_eq!(d.record_submission(t, pull(1, 1)), Err(DeviceError::TooFragmented));
    assert_eq!(d.pending_frames(), MAX_RUNS);
    assert_eq!(d.observe_padding(t, MAX_RUNS - 2), Ok(1));
    d.record_submission(t, pull(1, 1)).unwrap();
    assert_eq!(d.observe_padding(t, 0), Ok((MAX_RUNS / 2) as u64));
    assert_eq!(d.confirmed_audio_frames(), (MAX_RUNS / 2 + 1) as u64);
}

#[test]
fn coalescing_same_kind_does_not_exhaust_run_budget() {
    let (_, t, mut d) = running(MAX_RUNS + 2);
    for _ in 0..MAX_RUNS + 2 {
        d.record_submission(t, pull(1, 0)).unwrap();
    }
    assert_eq!(d.observe_padding(t, 0), Ok((MAX_RUNS + 2) as u64));
}
