use akula_music::{TrackKey, playback::{Event, Player, Ticket, Track, pcm::Format}};
use akula_music_wasapi_lab::{
    decode_worker::{DecodeWorker, Source, SourceError, SourceRead, WorkerError},
    output_worker::{Device, DeviceFault, OutputPhase, OutputWorker, PlaybackError, Snapshot},
};
use std::{num::NonZeroU64, sync::{Arc, Mutex, atomic::{AtomicBool, AtomicUsize, Ordering}, mpsc}, thread, time::{Duration, Instant}};

fn load() -> (Player, Ticket) {
    let mut p = Player::new(NonZeroU64::new(1).unwrap());
    let track = Track::new(TrackKey::new("mock", "track").unwrap(), 10_000).unwrap();
    let t = p.replace(vec![track], 0).unwrap().ticket();
    (p,t)
}

fn format() -> Format { Format::new(8_000, 1).unwrap() }

fn wait(mut predicate: impl FnMut() -> bool) {
    let deadline = Instant::now() + Duration::from_secs(8);
    while !predicate() {
        assert!(Instant::now() < deadline, "seek did not make progress");
        thread::sleep(Duration::from_millis(2));
    }
}

fn snap(w: &OutputWorker, mut predicate: impl FnMut(Snapshot) -> bool) -> Snapshot {
    let mut result = None;
    wait(|| {
        if let Some(s) = w.snapshot() {
            if predicate(s) { result = Some(s); return true; }
        }
        false
    });
    result.unwrap()
}

struct Sequence { remaining: usize, value: i16, format: Format }
impl Source for Sequence {
    fn format(&self) -> Format { self.format }
    fn read(&mut self, pcm: &mut [i16]) -> Result<SourceRead, SourceError> {
        let n = (pcm.len() / self.format.channels()).min(self.remaining);
        if n == 0 { return Ok(SourceRead::End); }
        pcm[..n * self.format.channels()].fill(self.value);
        self.remaining -= n;
        Ok(SourceRead::Frames(n))
    }
}
fn source(t: Ticket, n: usize, value: i16, f: Format) -> Result<DecodeWorker, WorkerError> {
    DecodeWorker::spawn(t, move || Ok(Sequence { remaining: n, value, format: f }))
}

#[derive(Default)]
struct Probe {
    drain: AtomicBool,
    pending: AtomicUsize,
    resets: AtomicUsize,
    discarded: AtomicUsize,
    fail_reset: AtomicBool,
    submitted: Mutex<Vec<i16>>,
    reset_at: AtomicUsize,
    opened: Mutex<Vec<(Ticket,u64)>>,
}
struct Sink {
    probe: Arc<Probe>, ticket: Ticket, pending: usize, confirmed: u64, running: bool,
}
impl Sink {
    fn new(probe: Arc<Probe>, ticket: Ticket) -> Self {
        Self { probe,ticket,pending:0,confirmed:0,running:false }
    }
    fn settle(&mut self) {
        if self.running && self.probe.drain.load(Ordering::Acquire) {
            self.confirmed += self.pending as u64;
            self.pending = 0;
            self.probe.pending.store(0, Ordering::Release);
        }
    }
}
impl Device for Sink {
    fn capacity(&self) -> usize { 400 }
    fn available(&mut self, t: Ticket) -> Result<usize, DeviceFault> {
        assert_eq!(t,self.ticket); self.settle(); Ok(400-self.pending)
    }
    fn confirmed(&self) -> u64 { self.confirmed }
    fn prepare(&mut self, t: Ticket) -> Result<(), DeviceFault> {
        assert!(!self.running); self.ticket=t; Ok(())
    }
    fn start(&mut self, t: Ticket) -> Result<(), DeviceFault> {
        assert_eq!(t,self.ticket); assert!(self.pending>0); self.running=true; Ok(())
    }
    fn pause(&mut self, t: Ticket) -> Result<(), DeviceFault> {
        self.settle(); self.running=false; self.ticket=t; Ok(())
    }
    fn seek_reset(&mut self, t: Ticket) -> Result<(), DeviceFault> {
        self.settle();
        self.running=false;
        if self.probe.fail_reset.load(Ordering::Acquire) { return Err(DeviceFault::Native); }
        self.probe.discarded.fetch_add(self.pending, Ordering::AcqRel);
        self.probe.reset_at.store(self.probe.submitted.lock().unwrap().len(), Ordering::Release);
        self.pending=0;
        self.probe.pending.store(0, Ordering::Release);
        self.ticket=t;
        self.probe.resets.fetch_add(1, Ordering::AcqRel);
        Ok(())
    }
    fn submit(&mut self, t: Ticket, pcm: &[i16]) -> Result<(), DeviceFault> {
        assert_eq!(t,self.ticket);
        assert!(pcm.len()<=400-self.pending);
        self.pending+=pcm.len();
        self.probe.submitted.lock().unwrap().extend_from_slice(pcm);
        self.probe.pending.store(self.pending, Ordering::Release);
        Ok(())
    }
    fn finish(&mut self, t: Ticket) -> Result<(), DeviceFault> {
        assert_eq!(t,self.ticket); self.settle(); self.running=false; Ok(())
    }
}
fn worker(t: Ticket, decoder: DecodeWorker, probe: Arc<Probe>, next_format: Format) -> OutputWorker {
    let owned=probe.clone();
    OutputWorker::spawn_seekable(t, decoder,
        move |_,t| Ok(Sink::new(owned,t)),
        move |ticket,ms| {
            probe.opened.lock().unwrap().push((ticket,ms));
            source(ticket,123,22,next_format)
        }).unwrap()
}
fn start(p: &mut Player,t: Ticket,w: &OutputWorker) -> Ticket {
    snap(w, |s| s.phase==OutputPhase::Ready);
    let active=p.receive(t,Event::Ready).unwrap().unwrap().ticket();
    w.set_paused(active,false).unwrap();
    active
}
fn finish(w: &mut OutputWorker) -> Snapshot {
    wait(|| w.join_finished().unwrap());
    snap(w, |_| true)
}

#[test]
fn seek_discards_unconfirmed_pcm_preserves_clock_and_requires_fresh_resume() {
    let (mut p,t)=load();
    let probe=Arc::new(Probe::default());
    probe.drain.store(true,Ordering::Release);
    let mut w=worker(t,source(t,64_000,11,format()).unwrap(),probe.clone(),format());
    let active=start(&mut p,t,&w);
    let before=snap(&w,|s| s.confirmed_frames>0).confirmed_frames;
    probe.drain.store(false,Ordering::Release);
    wait(|| probe.pending.load(Ordering::Acquire)==400);
    let seek=p.seek(2_000).unwrap().ticket();
    w.seek(seek,2_000).unwrap();
    let positioned=snap(&w,|s| s.ticket==seek && s.phase==(OutputPhase::Seeked { requested_ms:2_000 }));
    assert!(positioned.confirmed_frames>=before);
    assert_eq!(probe.discarded.load(Ordering::Acquire),400);
    assert_eq!(probe.pending.load(Ordering::Acquire),0);
    // Duplicate/old authorization cannot resume the new source.
    w.set_paused(active,false).unwrap();
    thread::sleep(Duration::from_millis(40));
    let held=snap(&w, |_| true);
    assert_eq!(held.phase,positioned.phase);
    assert_eq!(held.confirmed_frames,positioned.confirmed_frames);
    let next=p.receive(seek,Event::Seeked { position_ms:2_000 }).unwrap().unwrap().ticket();
    probe.drain.store(true,Ordering::Release);
    w.set_paused(next,false).unwrap();
    let done=finish(&mut w);
    assert_eq!(done.phase,OutputPhase::Ended);
    assert_eq!(done.confirmed_frames,positioned.confirmed_frames+123);
    assert_eq!(done.listened_ms,done.confirmed_frames*1_000/8_000);
    let data=probe.submitted.lock().unwrap();
    let reset=probe.reset_at.load(Ordering::Acquire);
    assert!(data[..reset].iter().all(|v| *v==11));
    assert_eq!(&data[reset..],&[22;123]);
}

#[test]
fn seek_while_paused_requires_controller_ack_and_stays_paused() {
    let (mut p,t)=load();
    let probe=Arc::new(Probe::default());
    let mut w=worker(t,source(t,8_000,11,format()).unwrap(),probe.clone(),format());
    start(&mut p,t,&w);
    snap(&w,|s| s.phase==OutputPhase::Playing);
    let pause=p.set_paused(true).unwrap().unwrap().ticket();
    w.set_paused(pause,true).unwrap();
    snap(&w,|s| s.phase==OutputPhase::Paused && s.ticket==pause);
    let seek=p.seek(900).unwrap().ticket();
    w.seek(seek,900).unwrap();
    snap(&w,|s| s.phase==(OutputPhase::Seeked { requested_ms:900 }));
    let effect=p.receive(seek,Event::Seeked{position_ms:900}).unwrap().unwrap();
    assert!(matches!(effect,akula_music::playback::Effect::SetPaused{paused:true,..}));
    w.set_paused(effect.ticket(),true).unwrap();
    snap(&w,|s| s.phase==OutputPhase::Paused && s.ticket==effect.ticket());
    assert_eq!(probe.pending.load(Ordering::Acquire),0);
    assert_eq!(snap(&w, |_| true).confirmed_frames,0);
    w.stop();
    assert!(finish(&mut w).cleaned);
}

struct Blocked { entered:mpsc::Sender<()>, release:mpsc::Receiver<()> }
impl Source for Blocked {
    fn format(&self)->Format { format() }
    fn read(&mut self,pcm:&mut [i16])->Result<SourceRead,SourceError> {
        self.entered.send(()).unwrap();
        self.release.recv().unwrap();
        pcm[0]=99;
        Ok(SourceRead::Frames(1))
    }
}
fn blocked(t:Ticket)->(DecodeWorker,mpsc::Receiver<()>,mpsc::Sender<()>) {
    let (entered,observed)=mpsc::channel();
    let (release,rx)=mpsc::channel();
    let worker=DecodeWorker::spawn(t,move || Ok(Blocked{entered,release:rx})).unwrap();
    (worker,observed,release)
}

#[test]
fn superseding_seek_waits_for_old_join_and_opens_only_latest_target() {
    let (mut p,t)=load();
    let probe=Arc::new(Probe::default());
    let (decoder,entered,release)=blocked(t);
    let mut w=worker(t,decoder,probe.clone(),format());
    start(&mut p,t,&w);
    entered.recv_timeout(Duration::from_secs(5)).unwrap();
    let a=p.seek(1_000).unwrap().ticket();
    w.seek(a,1_000).unwrap();
    snap(&w,|s| s.ticket==a && s.phase==OutputPhase::Seeking);
    let b=p.seek(3_000).unwrap().ticket();
    w.seek(b,3_000).unwrap();
    snap(&w,|s| s.ticket==b && s.phase==OutputPhase::Seeking);
    assert!(probe.opened.lock().unwrap().is_empty());
    assert_eq!(probe.resets.load(Ordering::Acquire),2);
    release.send(()).unwrap();
    snap(&w,|s| s.ticket==b && s.phase==(OutputPhase::Seeked {requested_ms:3_000}));
    assert_eq!(&*probe.opened.lock().unwrap(),&[(b,3_000)]);
    assert!(probe.submitted.lock().unwrap().is_empty());
    w.stop();
    assert!(finish(&mut w).cleaned);
}

#[test]
fn stop_during_seek_never_spawns_replacement() {
    let (mut p,t)=load();
    let probe=Arc::new(Probe::default());
    let (decoder,entered,release)=blocked(t);
    let mut w=worker(t,decoder,probe.clone(),format());
    start(&mut p,t,&w);
    entered.recv_timeout(Duration::from_secs(5)).unwrap();
    let seek=p.seek(1_000).unwrap().ticket();
    w.seek(seek,1_000).unwrap();
    snap(&w,|s| s.phase==OutputPhase::Seeking);
    w.stop();
    let stopped=snap(&w,|s| s.phase==OutputPhase::Stopped);
    assert!(!stopped.cleaned);
    assert!(!w.join_finished().unwrap());
    release.send(()).unwrap();
    assert!(finish(&mut w).cleaned);
    assert!(probe.opened.lock().unwrap().is_empty());
}

#[test]
fn replacement_format_mismatch_fails_closed() {
    let (mut p,t)=load();
    let probe=Arc::new(Probe::default());
    let mut w=worker(t,source(t,8_000,11,format()).unwrap(),probe.clone(),Format::new(48_000,2).unwrap());
    start(&mut p,t,&w);
    snap(&w,|s| s.phase==OutputPhase::Playing);
    let seek=p.seek(1_000).unwrap().ticket();
    w.seek(seek,1_000).unwrap();
    let done=finish(&mut w);
    assert_eq!(done.ticket,seek);
    assert_eq!(done.phase,OutputPhase::Failed(PlaybackError::Decode(WorkerError::FormatMismatch)));
    assert!(done.cleaned);
}

#[test]
fn reset_error_reports_new_ticket_without_opening_source() {
    let (mut p,t)=load();
    let probe=Arc::new(Probe::default());
    let mut w=worker(t,source(t,8_000,11,format()).unwrap(),probe.clone(),format());
    start(&mut p,t,&w);
    snap(&w,|s| s.phase==OutputPhase::Playing);
    probe.fail_reset.store(true,Ordering::Release);
    let seek=p.seek(1_000).unwrap().ticket();
    w.seek(seek,1_000).unwrap();
    let done=finish(&mut w);
    assert_eq!(done.ticket,seek);
    assert_eq!(done.phase,OutputPhase::Failed(PlaybackError::Device(DeviceFault::Native)));
    assert_eq!(done.confirmed_frames,0);
    assert!(probe.opened.lock().unwrap().is_empty());
}

#[test]
fn nonseekable_worker_rejects_seek_before_queueing() {
    let (mut p,t)=load();
    let probe=Arc::new(Probe::default());
    let decoder=source(t,8_000,11,format()).unwrap();
    let mut w=OutputWorker::spawn(t,decoder,move |_,t| Ok(Sink::new(probe,t))).unwrap();
    start(&mut p,t,&w);
    let seek=p.seek(1_000).unwrap().ticket();
    assert_eq!(w.seek(seek,1_000),Err(PlaybackError::UnsupportedSeek));
    w.stop();
    assert!(finish(&mut w).cleaned);
}
