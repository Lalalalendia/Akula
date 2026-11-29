use akula_music::{TrackKey, playback::{Event, Player, Ticket, Track, pcm::Format}};
use akula_music_wasapi_lab::{
    decode_worker::{DecodeWorker, Source, SourceError, SourceRead},
    output_worker::{Device, DeviceFault, OutputPhase, OutputWorker, PlaybackError, Snapshot},
};
use std::{num::NonZeroU64, sync::{Arc, atomic::{AtomicBool, AtomicUsize, Ordering}, mpsc}, thread, time::{Duration, Instant}};

fn load() -> (Player, Ticket) {
    let mut p = Player::new(NonZeroU64::new(1).unwrap());
    let track = Track::new(TrackKey::new("mock", "track").unwrap(), 10_000).unwrap();
    let t = p.replace(vec![track], 0).unwrap().ticket();
    (p,t)
}

fn wait(mut predicate: impl FnMut() -> bool) {
    let deadline = Instant::now() + Duration::from_secs(8);
    while !predicate() {
        assert!(Instant::now() < deadline, "output did not make progress");
        thread::sleep(Duration::from_millis(2));
    }
}

fn snapshot(w: &OutputWorker) -> Snapshot {
    let mut value = None;
    wait(|| { value = w.snapshot(); value.is_some() });
    value.unwrap()
}

fn format() -> Format { Format::new(8_000, 1).unwrap() }

struct Sequence { remaining: usize }
impl Source for Sequence {
    fn format(&self) -> Format { format() }
    fn read(&mut self, pcm: &mut [i16]) -> Result<SourceRead, SourceError> {
        let n = pcm.len().min(self.remaining);
        if n == 0 { return Ok(SourceRead::End); }
        pcm[..n].fill(42);
        self.remaining -= n;
        Ok(SourceRead::Frames(n))
    }
}

#[derive(Default)]
struct Probe {
    drain: AtomicBool,
    submitted: AtomicUsize,
    started_at: AtomicUsize,
    finished: AtomicBool,
    refuse_once: AtomicBool,
    fail: AtomicBool,
}

struct Sink {
    probe: Arc<Probe>,
    ticket: Ticket,
    pending: usize,
    confirmed: u64,
    running: bool,
}
impl Sink {
    fn new(probe: Arc<Probe>, ticket: Ticket) -> Self {
        Self { probe, ticket, pending: 0, confirmed: 0, running: false }
    }
    fn consume(&mut self) {
        if self.running && self.probe.drain.load(Ordering::Acquire) {
            self.confirmed += self.pending as u64;
            self.pending = 0;
        }
    }
}
impl Device for Sink {
    fn capacity(&self) -> usize { 400 }
    fn available(&mut self, t: Ticket) -> Result<usize, DeviceFault> {
        assert_eq!(t,self.ticket);
        self.consume();
        Ok(self.capacity() - self.pending)
    }
    fn confirmed(&self) -> u64 { self.confirmed }
    fn prepare(&mut self, t: Ticket) -> Result<(), DeviceFault> {
        assert!(!self.running);
        self.ticket = t; Ok(())
    }
    fn start(&mut self, t: Ticket) -> Result<(), DeviceFault> {
        assert_eq!(t,self.ticket);
        assert!(self.pending > 0);
        self.probe.started_at.store(self.pending, Ordering::Release);
        self.running = true; Ok(())
    }
    fn pause(&mut self, t: Ticket) -> Result<(), DeviceFault> {
        self.consume();
        self.running = false; self.ticket = t; Ok(())
    }
    fn submit(&mut self, t: Ticket, pcm: &[i16]) -> Result<(), DeviceFault> {
        assert_eq!(t,self.ticket);
        if self.probe.fail.load(Ordering::Acquire) { return Err(DeviceFault::Native); }
        if self.probe.refuse_once.swap(false, Ordering::AcqRel) { return Err(DeviceFault::Backpressure); }
        assert!(pcm.iter().all(|x| *x == 42));
        assert!(pcm.len() <= self.capacity() - self.pending);
        self.pending += pcm.len();
        self.probe.submitted.fetch_add(pcm.len(), Ordering::AcqRel);
        Ok(())
    }
    fn finish(&mut self, t: Ticket) -> Result<(), DeviceFault> {
        assert_eq!(t,self.ticket);
        self.consume(); self.running = false;
        self.probe.finished.store(true, Ordering::Release);
        Ok(())
    }
}

fn worker(load: Ticket, remaining: usize, probe: Arc<Probe>) -> OutputWorker {
    let decoder = DecodeWorker::spawn(load, move || Ok(Sequence { remaining })).unwrap();
    OutputWorker::spawn(load, decoder, move |_, t| Ok(Sink::new(probe,t))).unwrap()
}

fn run(p: &mut Player, load: Ticket, w: &OutputWorker) -> Ticket {
    wait(|| w.snapshot().is_some_and(|s| s.phase == OutputPhase::Ready));
    let ticket = p.receive(load, Event::Ready).unwrap().unwrap().ticket();
    w.set_paused(ticket, false).unwrap();
    ticket
}

#[test]
fn short_track_prefills_and_waits_for_real_device_drain() {
    let (mut p,t) = load();
    let probe = Arc::new(Probe::default());
    let mut w = worker(t, 123, probe.clone());
    run(&mut p,t,&w);
    wait(|| w.snapshot().is_some_and(|s| s.phase == OutputPhase::Playing));
    assert_eq!(probe.started_at.load(Ordering::Acquire), 123);
    assert_eq!(snapshot(&w).confirmed_frames, 0);
    thread::sleep(Duration::from_millis(40));
    assert_eq!(snapshot(&w).phase, OutputPhase::Playing);
    probe.drain.store(true, Ordering::Release);
    wait(|| w.snapshot().is_some_and(|s| s.phase == OutputPhase::Ended && s.cleaned));
    let s = snapshot(&w);
    assert_eq!(s.confirmed_frames,123);
    assert_eq!(s.listened_ms,15);
    assert!(probe.finished.load(Ordering::Acquire));
    wait(|| w.join_finished().unwrap());
}

#[test]
fn pause_retags_and_stale_resume_does_not_restart() {
    let (mut p,t) = load();
    let probe = Arc::new(Probe::default());
    let mut w = worker(t, 8_000, probe.clone());
    let active = run(&mut p,t,&w);
    wait(|| w.snapshot().is_some_and(|s| s.phase == OutputPhase::Playing));
    let pause = p.set_paused(true).unwrap().unwrap().ticket();
    w.set_paused(pause,true).unwrap();
    wait(|| w.snapshot().is_some_and(|s| s.phase == OutputPhase::Paused && s.ticket == pause));
    let frames = probe.submitted.load(Ordering::Acquire);
    w.set_paused(active,false).unwrap();
    probe.drain.store(true, Ordering::Release);
    thread::sleep(Duration::from_millis(40));
    assert_eq!(snapshot(&w).phase, OutputPhase::Paused);
    assert_eq!(probe.submitted.load(Ordering::Acquire),frames);
    assert_eq!(snapshot(&w).confirmed_frames,0);
    let resume = p.set_paused(false).unwrap().unwrap().ticket();
    w.set_paused(resume,false).unwrap();
    wait(|| w.snapshot().is_some_and(|s| s.ticket == resume && s.confirmed_frames > 0));
    w.stop();
    wait(|| w.join_finished().unwrap());
    assert_eq!(snapshot(&w).phase, OutputPhase::Stopped);
}

#[test]
fn backpressure_retries_without_double_submission() {
    let (mut p,t) = load();
    let probe = Arc::new(Probe::default());
    probe.refuse_once.store(true, Ordering::Release);
    probe.drain.store(true, Ordering::Release);
    let mut w = worker(t, 1_003, probe.clone());
    run(&mut p,t,&w);
    wait(|| w.snapshot().is_some_and(|s| s.phase == OutputPhase::Ended && s.cleaned));
    assert_eq!(probe.submitted.load(Ordering::Acquire),1_003);
    assert_eq!(snapshot(&w).confirmed_frames,1_003);
    wait(|| w.join_finished().unwrap());
}

#[test]
fn fatal_submit_is_failure_not_eof_or_credit() {
    let (mut p,t) = load();
    let probe = Arc::new(Probe::default());
    probe.fail.store(true, Ordering::Release);
    let mut w = worker(t, 1_000, probe.clone());
    run(&mut p,t,&w);
    wait(|| w.join_finished().unwrap());
    let s = snapshot(&w);
    assert_eq!(s.phase,OutputPhase::Failed(PlaybackError::Device(DeviceFault::Native)));
    assert_eq!(s.confirmed_frames,0);
    assert!(s.cleaned);
}

struct Blocked { entered: mpsc::Sender<()>, release: mpsc::Receiver<()> }
impl Source for Blocked {
    fn format(&self) -> Format { format() }
    fn read(&mut self, _: &mut [i16]) -> Result<SourceRead, SourceError> {
        self.entered.send(()).unwrap();
        self.release.recv().unwrap();
        Ok(SourceRead::End)
    }
}

#[test]
fn stop_releases_device_before_waiting_for_blocked_decoder() {
    let (mut p,t) = load();
    let (entered, observed) = mpsc::channel();
    let (release, rx) = mpsc::channel();
    let decoder = DecodeWorker::spawn(t, move || Ok(Blocked { entered, release: rx })).unwrap();
    let probe = Arc::new(Probe::default());
    let owned = probe.clone();
    let mut w = OutputWorker::spawn(t, decoder, move |_,t| Ok(Sink::new(owned,t))).unwrap();
    run(&mut p,t,&w);
    observed.recv_timeout(Duration::from_secs(5)).unwrap();
    w.stop();
    wait(|| w.snapshot().is_some_and(|s| s.phase == OutputPhase::Stopped));
    assert!(probe.finished.load(Ordering::Acquire));
    assert!(!snapshot(&w).cleaned);
    assert!(!w.join_finished().unwrap());
    release.send(()).unwrap();
    wait(|| w.join_finished().unwrap());
    assert!(snapshot(&w).cleaned);
}

#[test]
fn empty_source_never_starts_device() {
    let (mut p,t) = load();
    let probe = Arc::new(Probe::default());
    let mut w = worker(t,0,probe.clone());
    run(&mut p,t,&w);
    wait(|| w.join_finished().unwrap());
    assert_eq!(snapshot(&w).phase,OutputPhase::Ended);
    assert_eq!(probe.started_at.load(Ordering::Acquire),0);
    assert_eq!(snapshot(&w).confirmed_frames,0);
}
