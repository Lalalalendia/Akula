use akula_music::{TrackKey, playback::{Event, Player, Ticket, Track, pcm::Format}};
use akula_music_wasapi_lab::{
    decode_worker::{DecodeWorker, Source, SourceError, SourceRead, WorkerError},
    output_worker::{Device, DeviceFault, OutputPhase, OutputWorker, PlaybackError, Snapshot},
};
use std::{num::NonZeroU64, sync::{Arc, atomic::{AtomicBool, AtomicUsize, Ordering}, mpsc}, thread, time::{Duration, Instant}};

fn load() -> (Player, Ticket) {
    let mut p = Player::new(NonZeroU64::new(1).unwrap());
    let t = p.replace(vec![Track::new(TrackKey::new("mock", "track").unwrap(), 10_000).unwrap()], 0).unwrap().ticket();
    (p,t)
}
fn format() -> Format { Format::new(8_000, 1).unwrap() }
fn wait(mut predicate: impl FnMut() -> bool) {
    let deadline = Instant::now() + Duration::from_secs(8);
    while !predicate() {
        assert!(Instant::now() < deadline, "recovery did not make progress");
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
fn finished(w: &mut OutputWorker) -> Snapshot {
    wait(|| w.join_finished().unwrap());
    snap(w, |_| true)
}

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
fn source(t: Ticket, n: usize) -> Result<DecodeWorker, WorkerError> {
    DecodeWorker::spawn(t, move || Ok(Sequence { remaining:n }))
}

#[derive(Default)]
struct Probe {
    drain: AtomicBool,
    lost: AtomicBool,
    generic: AtomicBool,
    unavailable: AtomicBool,
    reset_loss: AtomicBool,
    submit_loss: AtomicBool,
    attempts: AtomicUsize,
    sources: AtomicUsize,
    live: AtomicUsize,
    pending: AtomicUsize,
    discarded: AtomicUsize,
}
struct Sink {
    probe: Arc<Probe>, ticket: Ticket, pending: usize, confirmed: u64,
    running: bool, capacity: usize,
}
impl Sink {
    fn new(probe: Arc<Probe>, ticket: Ticket, capacity: usize) -> Self {
        assert_eq!(probe.live.fetch_add(1, Ordering::AcqRel),0,"old device must be dropped first");
        Self { probe,ticket,pending:0,confirmed:0,running:false,capacity }
    }
    fn settle(&mut self) {
        if self.running && self.probe.drain.load(Ordering::Acquire) {
            self.confirmed += self.pending as u64;
            self.pending = 0;
            self.probe.pending.store(0, Ordering::Release);
        }
    }
    fn check(&self) -> Result<(),DeviceFault> {
        if self.probe.generic.load(Ordering::Acquire) { return Err(DeviceFault::Native); }
        if self.probe.lost.load(Ordering::Acquire) { return Err(DeviceFault::Lost); }
        Ok(())
    }
}
impl Drop for Sink {
    fn drop(&mut self) {
        self.probe.discarded.fetch_add(self.pending,Ordering::AcqRel);
        self.probe.pending.store(0,Ordering::Release);
        assert_eq!(self.probe.live.fetch_sub(1,Ordering::AcqRel),1);
    }
}
impl Device for Sink {
    fn capacity(&self) -> usize { self.capacity }
    fn available(&mut self,t:Ticket)->Result<usize,DeviceFault> {
        assert_eq!(t,self.ticket); self.check()?; self.settle(); Ok(self.capacity-self.pending)
    }
    fn confirmed(&self)->u64 { self.confirmed }
    fn prepare(&mut self,t:Ticket)->Result<(),DeviceFault> {
        self.check()?; assert!(!self.running); self.ticket=t; Ok(())
    }
    fn start(&mut self,t:Ticket)->Result<(),DeviceFault> {
        assert_eq!(t,self.ticket); self.check()?; assert!(self.pending>0); self.running=true; Ok(())
    }
    fn pause(&mut self,t:Ticket)->Result<(),DeviceFault> {
        self.check()?; self.settle(); self.running=false; self.ticket=t; Ok(())
    }
    fn seek_reset(&mut self,t:Ticket)->Result<(),DeviceFault> {
        self.check()?;
        self.settle(); self.running=false;
        if self.probe.reset_loss.swap(false,Ordering::AcqRel) { return Err(DeviceFault::Lost); }
        self.probe.discarded.fetch_add(self.pending,Ordering::AcqRel);
        self.pending=0; self.probe.pending.store(0,Ordering::Release);
        self.ticket=t; Ok(())
    }
    fn submit(&mut self,t:Ticket,pcm:&[i16])->Result<(),DeviceFault> {
        assert_eq!(t,self.ticket); self.check()?;
        assert!(pcm.len()<=self.capacity-self.pending);
        self.pending+=pcm.len();
        self.probe.pending.store(self.pending,Ordering::Release);
        // Model an ambiguous native release: device may have taken bytes.
        if self.probe.submit_loss.swap(false,Ordering::AcqRel) { return Err(DeviceFault::Lost); }
        Ok(())
    }
    fn finish(&mut self,t:Ticket)->Result<(),DeviceFault> {
        assert_eq!(t,self.ticket); self.check()?; self.settle(); self.running=false; Ok(())
    }
}
fn worker(t:Ticket, decoder:DecodeWorker, probe:Arc<Probe>)->OutputWorker {
    let initial=probe.clone();
    let reopen=probe.clone();
    OutputWorker::spawn_recoverable(t,decoder,
        move |_,t| Ok(Sink::new(initial,t,400)),
        move |_,t| {
            assert_eq!(reopen.live.load(Ordering::Acquire),0);
            reopen.attempts.fetch_add(1,Ordering::AcqRel);
            if reopen.unavailable.load(Ordering::Acquire) { return Err(DeviceFault::Lost); }
            reopen.lost.store(false,Ordering::Release);
            Ok(Sink::new(reopen.clone(),t,64))
        },
        move |ticket,_| {
            probe.sources.fetch_add(1,Ordering::AcqRel);
            source(ticket,123)
        }).unwrap()
}
fn start(p:&mut Player,t:Ticket,w:&OutputWorker)->Ticket {
    snap(w,|s| s.phase==OutputPhase::Ready);
    let active=p.receive(t,Event::Ready).unwrap().unwrap().ticket();
    w.set_paused(active,false).unwrap();
    active
}
fn reposition(p:&mut Player,w:&OutputWorker,ms:u64)->Ticket {
    let t=p.seek(ms).unwrap().ticket();
    w.seek(t,ms).unwrap();
    t
}
fn resume(p:&mut Player,w:&OutputWorker,t:Ticket,ms:u64) {
    let next=p.receive(t,Event::Seeked{position_ms:ms}).unwrap().unwrap();
    w.set_paused(next.ticket(),false).unwrap();
}

#[test]
fn loss_releases_old_endpoint_and_reopens_only_on_explicit_seek() {
    let (mut p,t)=load();
    let probe=Arc::new(Probe::default());
    probe.drain.store(true,Ordering::Release);
    let mut w=worker(t,source(t,64_000).unwrap(),probe.clone());
    start(&mut p,t,&w);
    snap(&w,|s| s.confirmed_frames>0);
    probe.drain.store(false,Ordering::Release);
    wait(|| probe.pending.load(Ordering::Acquire)==400);
    let before=snap(&w, |_| true).confirmed_frames;
    probe.lost.store(true,Ordering::Release);
    let lost=snap(&w,|s| s.phase==OutputPhase::DeviceLost);
    assert_eq!(lost.confirmed_frames,before);
    assert_eq!(probe.live.load(Ordering::Acquire),0);
    assert_eq!(probe.discarded.load(Ordering::Acquire),400);
    assert_eq!(probe.attempts.load(Ordering::Acquire),0);
    probe.unavailable.store(true,Ordering::Release);
    let first=reposition(&mut p,&w,1_000);
    let still=snap(&w,|s| s.phase==OutputPhase::DeviceLost && s.ticket==first);
    assert_eq!(still.confirmed_frames,lost.confirmed_frames);
    assert_eq!(probe.attempts.load(Ordering::Acquire),1);
    assert_eq!(probe.sources.load(Ordering::Acquire),0);
    probe.unavailable.store(false,Ordering::Release);
    let second=reposition(&mut p,&w,2_000);
    let held=snap(&w,|s| s.phase==(OutputPhase::Seeked {requested_ms:2_000}));
    assert_eq!(held.ticket,second);
    assert_eq!(held.confirmed_frames,lost.confirmed_frames);
    assert_eq!(probe.pending.load(Ordering::Acquire),0);
    assert_eq!(probe.attempts.load(Ordering::Acquire),2);
    assert_eq!(probe.sources.load(Ordering::Acquire),1);
    probe.drain.store(true,Ordering::Release);
    resume(&mut p,&w,second,2_000);
    let done=finished(&mut w);
    assert_eq!(done.phase,OutputPhase::Ended);
    assert_eq!(done.confirmed_frames,lost.confirmed_frames+123);
    assert_eq!(done.listened_ms,done.confirmed_frames*1_000/8_000);
    assert!(done.cleaned);
    assert_eq!(probe.live.load(Ordering::Acquire),0);
}

#[test]
fn ambiguous_submit_is_not_credited_and_requires_fresh_source() {
    let (mut p,t)=load();
    let probe=Arc::new(Probe::default());
    probe.submit_loss.store(true,Ordering::Release);
    let mut w=worker(t,source(t,8_000).unwrap(),probe.clone());
    start(&mut p,t,&w);
    let lost=snap(&w,|s| s.phase==OutputPhase::DeviceLost);
    assert_eq!(lost.confirmed_frames,0);
    assert!(probe.discarded.load(Ordering::Acquire)>0);
    let seek=reposition(&mut p,&w,0);
    snap(&w,|s| s.phase==(OutputPhase::Seeked {requested_ms:0}));
    probe.drain.store(true,Ordering::Release);
    resume(&mut p,&w,seek,0);
    assert_eq!(finished(&mut w).confirmed_frames,123);
}

#[test]
fn loss_during_seek_reports_attempted_revision_and_preserves_receipts() {
    let (mut p,t)=load();
    let probe=Arc::new(Probe::default());
    probe.drain.store(true,Ordering::Release);
    let mut w=worker(t,source(t,64_000).unwrap(),probe.clone());
    start(&mut p,t,&w);
    let before=snap(&w,|s| s.confirmed_frames>0).confirmed_frames;
    probe.reset_loss.store(true,Ordering::Release);
    let seek=reposition(&mut p,&w,1_000);
    let lost=snap(&w,|s| s.phase==OutputPhase::DeviceLost);
    assert_eq!(lost.ticket,seek);
    assert!(lost.confirmed_frames>=before);
    assert_eq!(probe.sources.load(Ordering::Acquire),0);
    let retry=reposition(&mut p,&w,1_000);
    let held=snap(&w,|s| s.phase==(OutputPhase::Seeked {requested_ms:1_000}));
    assert_eq!(held.ticket,retry);
    assert_eq!(held.confirmed_frames,lost.confirmed_frames);
    w.stop();
    assert!(finished(&mut w).cleaned);
}

#[test]
fn pause_resume_while_lost_never_auto_routes_audio() {
    let (mut p,t)=load();
    let probe=Arc::new(Probe::default());
    let mut w=worker(t,source(t,8_000).unwrap(),probe.clone());
    let active=start(&mut p,t,&w);
    snap(&w,|s| s.phase==OutputPhase::Playing);
    probe.lost.store(true,Ordering::Release);
    snap(&w,|s| s.phase==OutputPhase::DeviceLost);
    let pause=p.set_paused(true).unwrap().unwrap().ticket();
    w.set_paused(pause,true).unwrap();
    snap(&w,|s| s.phase==OutputPhase::DeviceLost && s.ticket==pause);
    let resume=p.set_paused(false).unwrap().unwrap().ticket();
    w.set_paused(resume,false).unwrap();
    w.set_paused(active,false).unwrap();
    snap(&w,|s| s.phase==OutputPhase::DeviceLost && s.ticket==resume);
    assert_eq!(probe.attempts.load(Ordering::Acquire),0);
    assert_eq!(probe.live.load(Ordering::Acquire),0);
    w.stop();
    assert_eq!(finished(&mut w).phase,OutputPhase::Stopped);
}

struct Blocked { entered:mpsc::Sender<()>, release:mpsc::Receiver<()> }
impl Source for Blocked {
    fn format(&self)->Format { format() }
    fn read(&mut self,_:&mut [i16])->Result<SourceRead,SourceError> {
        self.entered.send(()).unwrap();
        self.release.recv().unwrap();
        Ok(SourceRead::End)
    }
}

#[test]
fn stop_during_loss_with_blocked_source_has_no_replacement() {
    let (mut p,t)=load();
    let probe=Arc::new(Probe::default());
    let (entered,observed)=mpsc::channel();
    let (release,rx)=mpsc::channel();
    let decoder=DecodeWorker::spawn(t,move || Ok(Blocked{entered,release:rx})).unwrap();
    let mut w=worker(t,decoder,probe.clone());
    start(&mut p,t,&w);
    observed.recv_timeout(Duration::from_secs(5)).unwrap();
    probe.lost.store(true,Ordering::Release);
    snap(&w,|s| s.phase==OutputPhase::DeviceLost);
    assert_eq!(probe.live.load(Ordering::Acquire),0);
    w.stop();
    let stopped=snap(&w,|s| s.phase==OutputPhase::Stopped);
    assert!(!stopped.cleaned);
    assert!(!w.join_finished().unwrap());
    release.send(()).unwrap();
    assert!(finished(&mut w).cleaned);
    assert_eq!(probe.attempts.load(Ordering::Acquire),0);
    assert_eq!(probe.sources.load(Ordering::Acquire),0);
}

#[test]
fn unclassified_fault_is_terminal_even_with_recovery_factory() {
    let (mut p,t)=load();
    let probe=Arc::new(Probe::default());
    let mut w=worker(t,source(t,8_000).unwrap(),probe.clone());
    start(&mut p,t,&w);
    snap(&w,|s| s.phase==OutputPhase::Playing);
    probe.generic.store(true,Ordering::Release);
    let done=finished(&mut w);
    assert_eq!(done.phase,OutputPhase::Failed(PlaybackError::Device(DeviceFault::Native)));
    assert!(done.cleaned);
    assert_eq!(probe.attempts.load(Ordering::Acquire),0);
}

#[test]
fn loss_without_recovery_factory_is_terminal() {
    let (mut p,t)=load();
    let probe=Arc::new(Probe::default());
    let owned=probe.clone();
    let mut w=OutputWorker::spawn(t,source(t,8_000).unwrap(),move |_,t| Ok(Sink::new(owned,t,400))).unwrap();
    start(&mut p,t,&w);
    snap(&w,|s| s.phase==OutputPhase::Playing);
    probe.lost.store(true,Ordering::Release);
    assert_eq!(finished(&mut w).phase,OutputPhase::Failed(PlaybackError::Device(DeviceFault::Lost)));
}
