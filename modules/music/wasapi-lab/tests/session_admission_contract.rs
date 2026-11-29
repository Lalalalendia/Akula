use akula_music::{TrackKey, playback::{Event, Player, Ticket, Track, pcm::Format}};
use akula_music_wasapi_lab::{
    decode_worker::{Source, SourceError, SourceRead, WorkerError},
    output_worker::{Device, DeviceFault, OutputPhase, OutputWorker, PlaybackError, SessionAdmission, Snapshot},
};
use std::{
    num::NonZeroU64,
    sync::{Arc, Barrier, atomic::{AtomicBool, AtomicUsize, Ordering}, mpsc},
    thread, time::{Duration, Instant},
};

fn load() -> (Player, Ticket) {
    let mut p = Player::new(NonZeroU64::new(1).unwrap());
    let t = p.replace(vec![Track::new(TrackKey::new("mock", "track").unwrap(), 10_000).unwrap()], 0).unwrap().ticket();
    (p,t)
}
fn format() -> Format { Format::new(8_000, 1).unwrap() }
fn wait(mut predicate: impl FnMut() -> bool) {
    let deadline = Instant::now() + Duration::from_secs(8);
    while !predicate() {
        assert!(Instant::now() < deadline, "managed session did not make progress");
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
fn finish(w: &mut OutputWorker) -> Snapshot {
    wait(|| w.join_finished().unwrap());
    snap(w, |_| true)
}
fn start(p: &mut Player,t: Ticket,w: &OutputWorker) {
    snap(w, |s| s.phase==OutputPhase::Ready);
    let active=p.receive(t,Event::Ready).unwrap().unwrap().ticket();
    w.set_paused(active,false).unwrap();
}

#[derive(Default)]
struct Probe {
    factories: AtomicUsize,
    sources: AtomicUsize,
    devices: AtomicUsize,
    opens: AtomicUsize,
    panic_on_poll: AtomicBool,
}
struct Sequence { remaining:usize, probe:Arc<Probe> }
impl Sequence {
    fn new(remaining:usize,probe:Arc<Probe>)->Self {
        probe.factories.fetch_add(1,Ordering::AcqRel);
        assert_eq!(probe.sources.fetch_add(1,Ordering::AcqRel),0,"two source owners");
        Self { remaining,probe }
    }
}
impl Drop for Sequence {
    fn drop(&mut self) {
        assert_eq!(self.probe.sources.fetch_sub(1,Ordering::AcqRel),1);
    }
}
impl Source for Sequence {
    fn format(&self)->Format { format() }
    fn read(&mut self, pcm:&mut [i16])->Result<SourceRead,SourceError> {
        let n=pcm.len().min(self.remaining);
        if n==0 { return Ok(SourceRead::End); }
        pcm[..n].fill(42);
        self.remaining-=n;
        Ok(SourceRead::Frames(n))
    }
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
struct Sink { probe:Arc<Probe>, ticket:Ticket, pending:usize, confirmed:u64, running:bool }
impl Sink {
    fn new(probe:Arc<Probe>,ticket:Ticket)->Self {
        probe.opens.fetch_add(1,Ordering::AcqRel);
        assert_eq!(probe.devices.fetch_add(1,Ordering::AcqRel),0,"two output owners");
        Self { probe,ticket,pending:0,confirmed:0,running:false }
    }
    fn settle(&mut self) {
        if self.running { self.confirmed+=self.pending as u64; self.pending=0; }
    }
}
impl Drop for Sink {
    fn drop(&mut self) { assert_eq!(self.probe.devices.fetch_sub(1,Ordering::AcqRel),1); }
}
impl Device for Sink {
    fn capacity(&self)->usize { 64 }
    fn available(&mut self,t:Ticket)->Result<usize,DeviceFault> {
        assert_eq!(t,self.ticket);
        assert!(!self.probe.panic_on_poll.load(Ordering::Acquire),"injected output panic");
        self.settle(); Ok(64-self.pending)
    }
    fn confirmed(&self)->u64 { self.confirmed }
    fn prepare(&mut self,t:Ticket)->Result<(),DeviceFault> {
        assert!(!self.running); self.ticket=t; Ok(())
    }
    fn start(&mut self,t:Ticket)->Result<(),DeviceFault> {
        assert_eq!(t,self.ticket); assert!(self.pending>0); self.running=true; Ok(())
    }
    fn pause(&mut self,t:Ticket)->Result<(),DeviceFault> {
        self.settle(); self.running=false; self.ticket=t; Ok(())
    }
    fn seek_reset(&mut self,t:Ticket)->Result<(),DeviceFault> {
        self.settle(); self.running=false; self.pending=0; self.ticket=t; Ok(())
    }
    fn submit(&mut self,t:Ticket,pcm:&[i16])->Result<(),DeviceFault> {
        assert_eq!(t,self.ticket); assert!(pcm.len()<=64-self.pending);
        self.pending+=pcm.len(); Ok(())
    }
    fn finish(&mut self,t:Ticket)->Result<(),DeviceFault> {
        assert_eq!(t,self.ticket); self.settle(); self.running=false; Ok(())
    }
}
fn managed<S:Source+'static>(gate:&SessionAdmission,t:Ticket,probe:Arc<Probe>,
    factory:impl FnOnce()->Result<S,SourceError>+Send+'static
)->Result<OutputWorker,PlaybackError> {
    let initial=probe.clone();
    let reopen=probe.clone();
    gate.spawn_recoverable(t,factory,
        move |_,t| Ok(Sink::new(initial,t)),
        move |_,t| Ok(Sink::new(reopen.clone(),t)),
        move |_,_| Ok(Sequence::new(64_000,probe.clone())))
}
fn sequence(gate:&SessionAdmission,t:Ticket,n:usize,probe:Arc<Probe>)->Result<OutputWorker,PlaybackError> {
    let owned=probe.clone();
    managed(gate,t,probe,move || Ok(Sequence::new(n,owned)))
}
fn blocked(gate:&SessionAdmission,t:Ticket,probe:Arc<Probe>)->(OutputWorker,mpsc::Receiver<()>,mpsc::Sender<()>) {
    let (entered,observed)=mpsc::channel();
    let (release,rx)=mpsc::channel();
    let w=managed(gate,t,probe,move || Ok(Blocked{entered,release:rx})).unwrap();
    (w,observed,release)
}

#[test]
fn sixteen_concurrent_callers_admit_one_without_starting_loser_factories() {
    let (_,t)=load();
    let gate=SessionAdmission::default();
    let probe=Arc::new(Probe::default());
    let barrier=Arc::new(Barrier::new(16));
    let results=thread::scope(|scope| {
        let mut handles=Vec::new();
        for _ in 0..16 {
            let g=&gate;
            let p=probe.clone();
            let b=barrier.clone();
            handles.push(scope.spawn(move || { b.wait(); sequence(g,t,64_000,p) }));
        }
        handles.into_iter().map(|h|h.join().unwrap()).collect::<Vec<_>>()
    });
    let mut winner=None;
    let mut rejected=0;
    for result in results {
        match result {
            Ok(w) => { assert!(winner.is_none()); winner=Some(w); }
            Err(PlaybackError::Busy) => rejected+=1,
            Err(e) => panic!("unexpected admission error {e:?}"),
        }
    }
    assert_eq!(rejected,15);
    let mut w=winner.unwrap();
    snap(&w,|s|s.phase==OutputPhase::Ready);
    assert!(gate.is_busy());
    assert_eq!(probe.factories.load(Ordering::Acquire),1);
    assert_eq!(probe.opens.load(Ordering::Acquire),1);
    w.stop(); assert!(finish(&mut w).cleaned);
    assert!(!gate.is_busy());
    assert_eq!(probe.sources.load(Ordering::Acquire),0);
    assert_eq!(probe.devices.load(Ordering::Acquire),0);
}

#[test]
fn dropping_handle_does_not_release_slot_while_source_read_is_blocked() {
    let (mut p,t)=load();
    let gate=SessionAdmission::default();
    let probe=Arc::new(Probe::default());
    let (w,entered,release)=blocked(&gate,t,probe.clone());
    start(&mut p,t,&w);
    entered.recv_timeout(Duration::from_secs(5)).unwrap();
    drop(w);
    wait(||probe.devices.load(Ordering::Acquire)==0);
    assert!(gate.is_busy());
    assert!(matches!(sequence(&gate,t,0,probe.clone()),Err(PlaybackError::Busy)));
    release.send(()).unwrap();
    wait(||!gate.is_busy());
    let mut next=sequence(&gate,load().1,0,probe).unwrap();
    next.stop(); assert!(finish(&mut next).cleaned);
}

#[test]
fn output_panic_keeps_slot_until_detached_decoder_really_releases_source() {
    let (mut p,t)=load();
    let gate=SessionAdmission::default();
    let probe=Arc::new(Probe::default());
    let (mut w,entered,release)=blocked(&gate,t,probe.clone());
    start(&mut p,t,&w);
    entered.recv_timeout(Duration::from_secs(5)).unwrap();
    probe.panic_on_poll.store(true,Ordering::Release);
    wait(|| match w.join_finished() {
        Ok(false)=>false,
        Err(PlaybackError::Panicked)=>true,
        other=>panic!("expected injected panic, got {other:?}"),
    });
    assert_eq!(probe.devices.load(Ordering::Acquire),0);
    assert!(gate.is_busy());
    drop(w);
    assert!(matches!(sequence(&gate,t,0,probe),Err(PlaybackError::Busy)));
    release.send(()).unwrap();
    wait(||!gate.is_busy());
}

#[test]
fn device_open_failure_releases_reservation_after_decoder_cleanup() {
    let (_,t)=load();
    let gate=SessionAdmission::default();
    let probe=Arc::new(Probe::default());
    let initial=probe.clone();
    let replacement=probe.clone();
    let mut w=gate.spawn_recoverable(t,
        move || Ok(Sequence::new(64_000,initial)),
        |_,_| Err::<Sink,_>(DeviceFault::Native),
        |_,_| Err::<Sink,_>(DeviceFault::Native),
        move |_,_| Ok(Sequence::new(64_000,replacement.clone()))).unwrap();
    let s=finish(&mut w);
    assert_eq!(s.phase,OutputPhase::Failed(PlaybackError::Device(DeviceFault::Native)));
    assert!(s.cleaned);
    assert!(!gate.is_busy());
    assert_eq!(probe.sources.load(Ordering::Acquire),0);
    assert_eq!(probe.opens.load(Ordering::Acquire),0);
}

#[test]
fn source_open_failure_never_opens_device_and_frees_reservation() {
    let (_,t)=load();
    let gate=SessionAdmission::default();
    let probe=Arc::new(Probe::default());
    let mut w=managed(&gate,t,probe.clone(),|| Err::<Sequence,_>(SourceError::Open)).unwrap();
    let s=finish(&mut w);
    assert_eq!(s.phase,OutputPhase::Failed(PlaybackError::Decode(WorkerError::Source(SourceError::Open))));
    assert!(s.cleaned);
    assert!(!gate.is_busy());
    assert_eq!(probe.opens.load(Ordering::Acquire),0);
}

#[test]
fn natural_completion_allows_new_session_even_if_old_ui_handle_is_retained() {
    let (mut p,t)=load();
    let gate=SessionAdmission::default();
    let probe=Arc::new(Probe::default());
    let mut old=sequence(&gate,t,123,probe.clone()).unwrap();
    start(&mut p,t,&old);
    let s=finish(&mut old);
    assert_eq!(s.phase,OutputPhase::Ended);
    assert_eq!(s.confirmed_frames,123);
    assert!(s.cleaned);
    assert!(!gate.is_busy());
    let mut new=sequence(&gate,load().1,64_000,probe).unwrap();
    snap(&new,|s|s.phase==OutputPhase::Ready);
    assert!(gate.is_busy());
    assert_eq!(snap(&old,|_|true),s);
    new.stop(); assert!(finish(&mut new).cleaned);
}

#[test]
fn seek_replaces_source_under_same_reservation_without_overlap() {
    let (mut p,t)=load();
    let gate=SessionAdmission::default();
    let probe=Arc::new(Probe::default());
    let mut w=sequence(&gate,t,64_000,probe.clone()).unwrap();
    start(&mut p,t,&w);
    snap(&w,|s|s.phase==OutputPhase::Playing);
    let seek=p.seek(1_000).unwrap().ticket();
    w.seek(seek,1_000).unwrap();
    snap(&w,|s|s.ticket==seek && s.phase==(OutputPhase::Seeked{requested_ms:1_000}));
    assert!(gate.is_busy());
    assert_eq!(probe.factories.load(Ordering::Acquire),2);
    assert_eq!(probe.sources.load(Ordering::Acquire),1);
    assert_eq!(probe.opens.load(Ordering::Acquire),1);
    assert!(matches!(sequence(&gate,t,0,probe.clone()),Err(PlaybackError::Busy)));
    w.stop(); assert!(finish(&mut w).cleaned);
    assert!(!gate.is_busy());
    assert_eq!(probe.sources.load(Ordering::Acquire),0);
}

#[test]
fn invalid_load_ticket_does_not_reserve_or_allocate_workers() {
    let (mut p,t)=load();
    let gate=SessionAdmission::default();
    let probe=Arc::new(Probe::default());
    let ready=p.receive(t,Event::Ready).unwrap().unwrap().ticket();
    assert!(matches!(sequence(&gate,ready,0,probe.clone()),Err(PlaybackError::InvalidTicket)));
    assert!(!gate.is_busy());
    assert_eq!(probe.factories.load(Ordering::Acquire),0);
    assert_eq!(probe.opens.load(Ordering::Acquire),0);
}
