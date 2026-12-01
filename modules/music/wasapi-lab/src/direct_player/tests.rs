use super::*;
use crate::{decode_worker::{DecodeWorker, Source, SourceError, SourceRead},
    output_worker::{Device, DeviceFault}};
use akula_music::{TrackKey, playback::pcm::Format};
use std::{sync::{Arc, atomic::{AtomicBool, Ordering}}, thread, time::{Duration, Instant}};

struct Samples(usize);
impl Source for Samples {
    fn format(&self) -> Format { Format::new(8_000, 1).unwrap() }
    fn read(&mut self, output: &mut [i16]) -> Result<SourceRead, SourceError> {
        let n = output.len().min(self.0);
        if n == 0 { return Ok(SourceRead::End); }
        output[..n].fill(42);
        self.0 -= n;
        Ok(SourceRead::Frames(n))
    }
}
struct Sink {
    drain: Arc<AtomicBool>,
    ticket: Ticket,
    queued: usize,
    confirmed: u64,
    running: bool,
}
impl Sink {
    fn settle(&mut self) {
        if self.running && self.drain.load(Ordering::Acquire) {
            self.confirmed += self.queued as u64;
            self.queued = 0;
        }
    }
}
impl Device for Sink {
    fn capacity(&self) -> usize { 400 }
    fn available(&mut self, ticket: Ticket) -> Result<usize, DeviceFault> {
        assert_eq!(ticket, self.ticket);
        self.settle();
        Ok(400 - self.queued)
    }
    fn confirmed(&self) -> u64 { self.confirmed }
    fn prepare(&mut self, ticket: Ticket) -> Result<(), DeviceFault> {
        assert!(!self.running);
        self.ticket = ticket;
        Ok(())
    }
    fn start(&mut self, ticket: Ticket) -> Result<(), DeviceFault> {
        assert_eq!(ticket, self.ticket);
        assert!(self.queued > 0);
        self.running = true;
        Ok(())
    }
    fn pause(&mut self, ticket: Ticket) -> Result<(), DeviceFault> {
        self.settle();
        self.running = false;
        self.ticket = ticket;
        Ok(())
    }
    fn seek_reset(&mut self, ticket: Ticket) -> Result<(), DeviceFault> {
        self.pause(ticket)?;
        self.queued = 0;
        Ok(())
    }
    fn submit(&mut self, ticket: Ticket, pcm: &[i16]) -> Result<(), DeviceFault> {
        assert_eq!(ticket, self.ticket);
        assert!(pcm.iter().all(|v| *v == 42));
        assert!(pcm.len() <= 400 - self.queued);
        self.queued += pcm.len();
        Ok(())
    }
    fn finish(&mut self, ticket: Ticket) -> Result<(), DeviceFault> {
        self.pause(ticket)
    }
}

fn session(drain: Arc<AtomicBool>) -> DirectPlayer {
    let track = Track::new(TrackKey::new("fixture", "direct").unwrap(), 10_000).unwrap();
    DirectPlayer::start_with(NonZeroU64::new(1).unwrap(), track, |t| {
        let decoder = DecodeWorker::spawn(t, || Ok(Samples(80_000)))?;
        OutputWorker::spawn_seekable(t, decoder,
            move |_, ticket| Ok(Sink { drain, ticket, queued: 0, confirmed: 0, running: false }),
            |ticket, _| DecodeWorker::spawn(ticket, || Ok(Samples(800))))
    }).unwrap()
}

fn wait(player: &mut DirectPlayer, predicate: impl Fn(DirectSnapshot) -> bool) -> DirectSnapshot {
    let deadline = Instant::now() + Duration::from_secs(8);
    loop {
        if let Some(s) = player.poll().unwrap() {
            if predicate(s) { return s; }
        }
        assert!(Instant::now() < deadline, "direct player did not progress");
        thread::sleep(Duration::from_millis(2));
    }
}

#[test]
fn direct_playback_pause_seek_resume_uses_confirmed_audio_not_seek_as_credit() {
    let drain = Arc::new(AtomicBool::new(false));
    let mut player = session(drain.clone());
    assert_eq!(player.seek(1), Err(DirectError::NotReady));
    let started = wait(&mut player, |s| s.output.phase == OutputPhase::Playing && !s.pending);
    assert_eq!(started.output.confirmed_frames, 0);
    player.set_paused(true).unwrap();
    assert_eq!(player.set_paused(false), Err(DirectError::NotReady));
    wait(&mut player, |s| s.output.phase == OutputPhase::Paused && !s.pending);
    assert_eq!(player.seek(10_001), Err(DirectError::Domain(Error::InvalidPosition)));
    player.seek(2_000).unwrap();
    let sought = wait(&mut player, |s| s.output.phase == OutputPhase::Paused && !s.pending);
    assert_eq!(sought.position_ms, 2_000);
    assert_eq!(sought.output.listened_ms, 0);
    drain.store(true, Ordering::Release);
    player.set_paused(false).unwrap();
    let ended = wait(&mut player, |s| s.output.phase == OutputPhase::Ended && s.joined);
    assert_eq!(ended.output.confirmed_frames, 800);
    assert_eq!(ended.output.listened_ms, 100);
    assert_eq!(ended.position_ms, 2_100);
    assert!(ended.output.cleaned);
    assert_eq!(player.set_paused(false), Err(DirectError::NotReady));
    assert!(player.join_finished().unwrap());
}

#[test]
fn stop_before_ready_never_autoplays() {
    let mut player = session(Arc::new(AtomicBool::new(true)));
    player.stop();
    let stopped = wait(&mut player, |s| s.output.phase == OutputPhase::Stopped && s.joined);
    assert!(stopped.output.cleaned);
    assert_eq!(stopped.output.confirmed_frames, 0);
    assert_eq!(player.set_paused(false), Err(DirectError::NotReady));
}
