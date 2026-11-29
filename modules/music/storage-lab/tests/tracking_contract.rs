use akula_music::{TrackKey, playback::{Event, Player, Ticket, Track, pcm::Format}};
use akula_music_storage::{FrameProgress, Store, StoredOutcome};
use akula_music_storage::tracking::{HistorySession, TrackedOutput, TrackingError, TrackingState};
use akula_music_wasapi_lab::{
    decode_worker::{DecodeWorker, Source, SourceError, SourceRead},
    output_worker::{Device, DeviceFault, OutputPhase, OutputWorker},
};
use std::{num::NonZeroU64,path::PathBuf,sync::{Arc,atomic::{AtomicU64,AtomicBool,Ordering}},thread,time::{Duration,Instant,SystemTime,UNIX_EPOCH}};
static NEXT:AtomicU64=AtomicU64::new(0);

struct Fixture(PathBuf);
impl Fixture {
    fn new()->Self {
        let n=SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos();
        let dir=std::env::temp_dir().join(format!("akula-tracked-{}-{n}-{}",std::process::id(),NEXT.fetch_add(1,Ordering::Relaxed)));
        std::fs::create_dir(&dir).unwrap(); Self(dir)
    }
    fn path(&self)->PathBuf {self.0.join("history.sqlite3")}
    fn open(&self)->Store {Store::open(&self.path()).unwrap()}
}
impl Drop for Fixture {fn drop(&mut self){let _=std::fs::remove_dir_all(&self.0);}}

fn load(owner:u64)->(Player,Ticket,Track) {
    let mut p=Player::new(NonZeroU64::new(owner).unwrap());
    let track=Track::new(TrackKey::new("local","witness").unwrap(),180_000).unwrap();
    let t=p.replace(vec![track.clone()],0).unwrap().ticket();
    (p,t,track)
}
fn spec(t:Ticket,track:Track)->HistorySession {
    HistorySession{account:"owner".into(),id:"a".into(),load:t,track}
}
fn format()->Format {Format::new(8_000,1).unwrap()}
fn wait(mut predicate:impl FnMut()->bool) {
    let deadline=Instant::now()+Duration::from_secs(8);
    while !predicate(){assert!(Instant::now()<deadline,"tracked output timeout");thread::sleep(Duration::from_millis(2));}
}
struct Sequence(usize);
impl Source for Sequence {
    fn format(&self)->Format {format()}
    fn read(&mut self, pcm:&mut [i16])->Result<SourceRead,SourceError>{
        let n=pcm.len().min(self.0);
        if n==0{return Ok(SourceRead::End)}
        self.0-=n; pcm[..n].fill(42); Ok(SourceRead::Frames(n))
    }
}
#[derive(Default)]
struct Probe { drain:AtomicBool, started:AtomicBool, submitted:AtomicU64 }
struct Sink {
    probe:Arc<Probe>,ticket:Ticket,pending:usize,confirmed:u64,running:bool,
}
impl Sink {
    fn new(probe:Arc<Probe>,ticket:Ticket)->Self {Self{probe,ticket,pending:0,confirmed:0,running:false}}
    fn settle(&mut self){
        if self.running && self.probe.drain.load(Ordering::Acquire){
            self.confirmed+=self.pending as u64; self.pending=0;
        }
    }
}
impl Device for Sink {
    fn capacity(&self)->usize {400}
    fn available(&mut self,t:Ticket)->Result<usize,DeviceFault>{assert_eq!(self.ticket,t);self.settle();Ok(400-self.pending)}
    fn confirmed(&self)->u64{self.confirmed}
    fn prepare(&mut self,t:Ticket)->Result<(),DeviceFault>{assert!(!self.running);self.ticket=t;Ok(())}
    fn start(&mut self,t:Ticket)->Result<(),DeviceFault>{
        assert_eq!(self.ticket,t);assert!(self.pending>0);
        self.probe.started.store(true,Ordering::Release);self.running=true;Ok(())
    }
    fn pause(&mut self,t:Ticket)->Result<(),DeviceFault>{self.settle();self.running=false;self.ticket=t;Ok(())}
    fn seek_reset(&mut self,t:Ticket)->Result<(),DeviceFault>{self.settle();self.running=false;self.pending=0;self.ticket=t;Ok(())}
    fn submit(&mut self,t:Ticket,pcm:&[i16])->Result<(),DeviceFault>{
        assert_eq!(self.ticket,t);assert!(pcm.len()<=400-self.pending);
        self.pending+=pcm.len();self.probe.submitted.fetch_add(pcm.len() as u64,Ordering::AcqRel);Ok(())
    }
    fn finish(&mut self,t:Ticket)->Result<(),DeviceFault>{assert_eq!(self.ticket,t);self.settle();self.running=false;Ok(())}
}
fn output(t:Ticket,n:usize,probe:Arc<Probe>)->OutputWorker {
    let decoder=DecodeWorker::spawn(t,move || Ok(Sequence(n))).unwrap();
    OutputWorker::spawn_seekable(t,decoder,move |_,t| Ok(Sink::new(probe,t)),
        |t,_| DecodeWorker::spawn(t,||Ok(Sequence(123)))).unwrap()
}
fn tracked(f:&Fixture,t:Ticket,track:Track,n:usize,probe:Arc<Probe>)->TrackedOutput {
    TrackedOutput::bind(output(t,n,probe),f.path(),spec(t,track)).unwrap()
}
fn ready(w:&mut TrackedOutput){
    wait(||matches!(w.tick().unwrap(),TrackingState::Recording(Some(_))));
    assert!(matches!(w.snapshot().map(|s|s.phase),Some(OutputPhase::Ready)|None));
}
fn begin(p:&mut Player,t:Ticket,w:&TrackedOutput)->Ticket {
    let active=p.receive(t,Event::Ready).unwrap().unwrap().ticket();
    w.set_paused(active,false).unwrap(); active
}
fn complete(w:&mut TrackedOutput)->Option<FrameProgress>{
    let mut result=None;
    wait(||match w.tick().unwrap(){TrackingState::Complete(p)=>{result=Some(p);true},_=>false});
    result.unwrap()
}
#[test]
fn actual_output_snapshot_reaches_real_sqlite_exactly_once() {
    let f=Fixture::new();let (mut p,t,track)=load(1);
    let probe=Arc::new(Probe::default());probe.drain.store(true,Ordering::Release);
    let mut w=tracked(&f,t,track,1_003,probe.clone());
    ready(&mut w);begin(&mut p,t,&w);
    let done=complete(&mut w).unwrap();
    assert_eq!(done.confirmed_frames,1_003);
    assert_eq!(done.listened_ms(),125);
    assert_eq!(done.outcome,Some(StoredOutcome::NaturalEnd));
    assert_eq!(probe.submitted.load(Ordering::Acquire),1_003);
    assert_eq!(w.tick().unwrap(),TrackingState::Complete(Some(done)));
    assert_eq!(f.open().frame_progress("owner","a").unwrap(),done);
    assert_eq!(f.open().frame_totals("owner").unwrap().sessions_with_audio,1);
}
#[test]
fn writer_admission_precedes_first_audio_even_when_database_is_locked(){
    let f=Fixture::new();drop(f.open());
    let (mut p,t,track)=load(1);let probe=Arc::new(Probe::default());
    probe.drain.store(true,Ordering::Release);
    let mut blocker=rusqlite::Connection::open(f.path()).unwrap();
    let tx=blocker.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate).unwrap();
    let mut w=tracked(&f,t,track,123,probe.clone());
    wait(||{w.tick().unwrap();w.snapshot().is_some_and(|s|s.phase==OutputPhase::Ready)});
    let active=p.receive(t,Event::Ready).unwrap().unwrap().ticket();
    assert_eq!(w.set_paused(active,false),Err(TrackingError::NotReady));
    assert_eq!(w.set_paused(active,true),Err(TrackingError::NotReady));
    assert!(!probe.started.load(Ordering::Acquire));
    tx.commit().unwrap();
    ready(&mut w);w.set_paused(active,false).unwrap();
    assert_eq!(complete(&mut w).unwrap().confirmed_frames,123);
}
#[test]
fn locked_writer_catches_up_to_final_snapshot_after_backpressure(){
    let f=Fixture::new();let (mut p,t,track)=load(1);
    let probe=Arc::new(Probe::default());probe.drain.store(true,Ordering::Release);
    let mut w=tracked(&f,t,track,6_401,probe.clone());
    ready(&mut w);
    let mut blocker=rusqlite::Connection::open(f.path()).unwrap();
    let tx=blocker.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate).unwrap();
    begin(&mut p,t,&w);
    let deadline=Instant::now()+Duration::from_millis(1500);
    loop {
        assert!(Instant::now()<deadline,"fake output unexpectedly slow while SQLite locked");
        let state=w.tick().unwrap();
        assert!(!matches!(state,TrackingState::Complete(_)));
        if w.snapshot().is_some_and(|s|s.phase==OutputPhase::Ended && s.cleaned){break;}
        thread::sleep(Duration::from_millis(2));
    }
    assert_eq!(probe.submitted.load(Ordering::Acquire),6_401);
    tx.commit().unwrap();
    let done=complete(&mut w).unwrap();
    assert_eq!(done.confirmed_frames,6_401);
    assert_eq!(done.outcome,Some(StoredOutcome::NaturalEnd));
    assert_eq!(f.open().frame_progress("owner","a").unwrap(),done);
}
#[test]
fn seek_and_stop_preserve_confirmed_count_without_position_credit(){
    let f=Fixture::new();let (mut p,t,track)=load(1);
    let probe=Arc::new(Probe::default());probe.drain.store(true,Ordering::Release);
    let mut w=tracked(&f,t,track,64_000,probe.clone());
    ready(&mut w);begin(&mut p,t,&w);
    wait(||{w.tick().unwrap();w.snapshot().is_some_and(|s|s.confirmed_frames>0)});
    probe.drain.store(false,Ordering::Release);
    let seek=p.seek(50_000).unwrap().ticket();w.seek(seek,50_000).unwrap();
    let mut before=0;
    wait(||{w.tick().unwrap();w.snapshot().is_some_and(|s|{
        if s.phase==(OutputPhase::Seeked{requested_ms:50_000}) {
            before=s.confirmed_frames;true
        }else{false}
    })});
    assert!(before>0);
    // Keep endpoint held and stop; seeking 50 s must not credit that position.
    w.stop();
    let done=complete(&mut w).unwrap();
    assert_eq!(done.confirmed_frames,before);
    assert_eq!(done.outcome,Some(StoredOutcome::Stopped));
    assert_eq!(f.open().frame_progress("owner","a").unwrap(),done);
}
#[test]
fn existing_durable_id_fails_closed_before_playback(){
    let f=Fixture::new();let (_p,t,track)=load(1);let probe=Arc::new(Probe::default());
    let mut db=f.open();
    db.begin_frames("owner","a",track.key(),180_000,t,8_000).unwrap();drop(db);
    let mut w=tracked(&f,t,track,123,probe.clone());
    wait(||match w.tick(){Ok(_)=>false,Err(TrackingError::Storage)=>true,other=>panic!("unexpected {other:?}")});
    assert_eq!(w.tick(),Err(TrackingError::Storage));
    assert!(!probe.started.load(Ordering::Acquire));
    assert_eq!(f.open().frame_progress("owner","a").unwrap().confirmed_frames,0);
}
#[test]
fn wrong_load_identity_is_rejected_before_storage(){
    let f=Fixture::new();let (_,t,track)=load(1);let (_,foreign,_)=load(2);
    let probe=Arc::new(Probe::default());
    let result=TrackedOutput::bind(output(t,123,probe.clone()),f.path(),spec(foreign,track));
    assert!(matches!(result,Err(TrackingError::InvalidSession)));
    assert!(!f.path().exists());assert!(!probe.started.load(Ordering::Acquire));
}
