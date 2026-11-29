use akula_music::{TrackKey, playback::{Event, Player, Ticket, Track, pcm::Format}};
use akula_music_storage::{FrameProgress, FrameReceipt, Store, StoreError, StoredOutcome};
use akula_music_storage::managed::{HistoryOwner, HistoryError};
use akula_music_storage::tracking::{TrackedOutput, TrackingState};
use akula_music_wasapi_lab::{decode_worker::{Source, SourceError, SourceRead}, output_worker::{SessionAdmission,Device,DeviceFault,OutputPhase}};
use std::{num::NonZeroU64,path::{Path,PathBuf},process::{Child,Command,Stdio},sync::{Arc,Barrier,mpsc,atomic::{AtomicU64,AtomicBool,Ordering}},thread,time::{Duration,Instant,SystemTime,UNIX_EPOCH}};
static NEXT:AtomicU64=AtomicU64::new(0);
const CHILD_ENV:&str="AKULA_MANAGED_HISTORY_WITNESS";

struct Fixture(PathBuf);
impl Fixture {
    fn new()->Self {
        let n=SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos();
        let dir=std::env::temp_dir().join(format!("akula-managed-{}-{n}-{}",std::process::id(),NEXT.fetch_add(1,Ordering::Relaxed)));
        std::fs::create_dir(&dir).unwrap();Self(dir)
    }
    fn open(&self)->Store {Store::open(&self.0.join("history.sqlite3")).unwrap()}
    fn acquire(&self)->HistoryOwner {HistoryOwner::acquire(&self.0).unwrap()}
}
impl Drop for Fixture {fn drop(&mut self){let _=std::fs::remove_dir_all(&self.0);}}
fn track()->Track {Track::new(TrackKey::new("local","witness").unwrap(),180_000).unwrap()}
fn format()->Format {Format::new(8_000,1).unwrap()}
fn id(owner:u64)->String {format!("managed:{owner}")}
fn wait(mut predicate:impl FnMut()->bool) {
    let deadline=Instant::now()+Duration::from_secs(8);
    while !predicate(){assert!(Instant::now()<deadline,"managed history timeout");thread::sleep(Duration::from_millis(2));}
}
fn reacquire(path:&Path)->HistoryOwner {
    let mut result=None;
    wait(||match HistoryOwner::acquire(path) {
        Ok(h)=>{result=Some(h);true},Err(HistoryError::Busy)=>false,Err(e)=>panic!("{e:?}"),
    });
    result.unwrap()
}
struct Sequence(usize);
impl Source for Sequence {
    fn format(&self)->Format{format()}
    fn read(&mut self,pcm:&mut [i16])->Result<SourceRead,SourceError>{
        let n=pcm.len().min(self.0);
        if n==0{return Ok(SourceRead::End)}
        self.0-=n;pcm[..n].fill(42);Ok(SourceRead::Frames(n))
    }
}
struct Blocked {entered:mpsc::Sender<()>,release:mpsc::Receiver<()>}
impl Source for Blocked {
    fn format(&self)->Format{format()}
    fn read(&mut self,_:&mut[i16])->Result<SourceRead,SourceError>{
        self.entered.send(()).unwrap();self.release.recv().unwrap();Ok(SourceRead::End)
    }
}
#[derive(Default)]
struct Probe {drain:AtomicBool}
struct Sink{ticket:Ticket,probe:Arc<Probe>,pending:usize,confirmed:u64,running:bool}
impl Sink{
    fn new(ticket:Ticket,probe:Arc<Probe>)->Self{Self{ticket,probe,pending:0,confirmed:0,running:false}}
    fn settle(&mut self){if self.running && self.probe.drain.load(Ordering::Acquire){self.confirmed+=self.pending as u64;self.pending=0;}}
}
impl Device for Sink{
    fn capacity(&self)->usize{400}
    fn available(&mut self,t:Ticket)->Result<usize,DeviceFault>{assert_eq!(self.ticket,t);self.settle();Ok(400-self.pending)}
    fn confirmed(&self)->u64{self.confirmed}
    fn prepare(&mut self,t:Ticket)->Result<(),DeviceFault>{assert!(!self.running);self.ticket=t;Ok(())}
    fn start(&mut self,t:Ticket)->Result<(),DeviceFault>{assert_eq!(self.ticket,t);assert!(self.pending>0);self.running=true;Ok(())}
    fn pause(&mut self,t:Ticket)->Result<(),DeviceFault>{self.settle();self.running=false;self.ticket=t;Ok(())}
    fn seek_reset(&mut self,t:Ticket)->Result<(),DeviceFault>{self.settle();self.running=false;self.pending=0;self.ticket=t;Ok(())}
    fn submit(&mut self,t:Ticket,pcm:&[i16])->Result<(),DeviceFault>{assert_eq!(self.ticket,t);assert!(pcm.len()<=400-self.pending);self.pending+=pcm.len();Ok(())}
    fn finish(&mut self,t:Ticket)->Result<(),DeviceFault>{assert_eq!(self.ticket,t);self.settle();self.running=false;Ok(())}
}
fn start<S:Source+'static>(owner:HistoryOwner,admission:&SessionAdmission,probe:Arc<Probe>,
    source:impl FnOnce(Ticket)->Result<S,SourceError>+Send+'static)->(Player,TrackedOutput)
{
    let reopen=probe.clone();
    owner.start_with(admission,"owner".into(),track(),source,
        move |_,t|Ok(Sink::new(t,probe)),move |_,t|Ok(Sink::new(t,reopen.clone())),
        |_,_|Ok(Sequence(123))).unwrap()
}
fn ready(p:&mut Player,w:&mut TrackedOutput){
    wait(||matches!(w.tick().unwrap(),TrackingState::Recording(Some(_))));
    let load=p.ticket();
    let active=p.receive(load,Event::Ready).unwrap().unwrap().ticket();
    w.set_paused(active,false).unwrap();
}
fn complete(w:&mut TrackedOutput)->FrameProgress{
    let mut value=None;
    wait(||match w.tick().unwrap(){TrackingState::Complete(Some(p))=>{value=Some(p);true},_=>false});
    value.unwrap()
}
fn legacy(db:&mut Store,owner:u64){
    let mut p=Player::new(NonZeroU64::new(owner).unwrap());
    let t=p.replace(vec![track()],0).unwrap().ticket();
    db.begin_frames("legacy","old",track().key(),180_000,t,8_000).unwrap();
    db.checkpoint_frames("legacy","old",FrameReceipt{ticket:t,sample_rate:8_000,confirmed_frames:800}).unwrap();
}

#[test]
fn sixteen_concurrent_acquisitions_admit_one_owner_and_canonical_alias_is_busy(){
    let f=Fixture::new();
    let b=Arc::new(Barrier::new(16));
    let results=thread::scope(|s|{
        let mut handles=Vec::new();
        for _ in 0..16 {let path=f.0.clone();let b=b.clone();handles.push(s.spawn(move||{b.wait();HistoryOwner::acquire(&path)}));}
        handles.into_iter().map(|h|h.join().unwrap()).collect::<Vec<_>>()
    });
    let mut winner=None;let mut busy=0;
    for result in results {
        match result {Ok(h)=>{assert!(winner.is_none());winner=Some(h)},Err(HistoryError::Busy)=>busy+=1,Err(e)=>panic!("{e:?}")}
    }
    assert_eq!(busy,15);
    let winner=winner.unwrap();
    assert_eq!(winner.owner().get(),1);
    assert!(matches!(HistoryOwner::acquire(&f.0.join(".")),Err(HistoryError::Busy)));
    drop(winner);
    assert_eq!(f.acquire().owner().get(),2);
}

#[test]
fn v2_migration_seeds_allocator_without_interrupting_unmanaged_history(){
    let f=Fixture::new();
    let conn=rusqlite::Connection::open(f.0.join("history.sqlite3")).unwrap();
    conn.execute_batch(include_str!("../src/schema.sql")).unwrap();
    conn.execute_batch(include_str!("../src/schema_v2.sql")).unwrap();
    conn.execute("INSERT INTO session VALUES('old','legacy','local','track',180000,NULL)",[]).unwrap();
    conn.execute("INSERT INTO frame_counter VALUES('old',900,1,1,8000,800)",[]).unwrap();
    drop(conn);
    let h=f.acquire();
    assert_eq!(h.owner().get(),901);assert_eq!(h.recovered(),0);
    let mut db=f.open();
    assert_eq!(db.frame_progress("legacy","old").unwrap().outcome,None);
    db.finish("legacy","old",StoredOutcome::Interrupted).unwrap();
    db.clear_account("legacy").unwrap();
    drop(db);drop(h);
    assert_eq!(f.acquire().owner().get(),902);
}

#[test]
fn natural_end_releases_lock_after_exact_commit_and_id_is_never_reused_after_delete(){
    let f=Fixture::new();let h=f.acquire();let first=h.owner().get();
    let admission=SessionAdmission::default();let probe=Arc::new(Probe::default());
    probe.drain.store(true,Ordering::Release);
    let (mut p,mut w)=start(h,&admission,probe,|_|Ok(Sequence(123)));
    ready(&mut p,&mut w);
    assert!(matches!(HistoryOwner::acquire(&f.0),Err(HistoryError::Busy)));
    let done=complete(&mut w);
    assert_eq!(done.confirmed_frames,123);assert_eq!(done.outcome,Some(StoredOutcome::NaturalEnd));
    let second=f.acquire();assert_eq!(second.owner().get(),first+1);assert_eq!(second.recovered(),0);
    let mut db=f.open();assert_eq!(db.frame_progress("owner",&id(first)).unwrap(),done);
    assert_eq!(db.clear_account("owner").unwrap(),1);
    drop(db);drop(second);
    assert_eq!(f.acquire().owner().get(),first+2);
    assert_eq!(w.tick().unwrap(),TrackingState::Complete(Some(done)));
}

#[test]
fn dropped_host_cannot_recover_until_blocked_decoder_and_writer_release_lock(){
    let f=Fixture::new();let h=f.acquire();let first=h.owner().get();
    let admission=SessionAdmission::default();
    let (entered,observed)=mpsc::channel();let (release,rx)=mpsc::channel();
    let (mut p,mut w)=start(h,&admission,Arc::new(Probe::default()),move |_|Ok(Blocked{entered,release:rx}));
    ready(&mut p,&mut w);
    observed.recv_timeout(Duration::from_secs(5)).unwrap();
    drop(w);
    assert!(matches!(HistoryOwner::acquire(&f.0),Err(HistoryError::Busy)));
    assert_eq!(f.open().frame_progress("owner",&id(first)).unwrap().outcome,None);
    release.send(()).unwrap();
    let recovered=reacquire(&f.0);
    assert_eq!(recovered.recovered(),1);
    let saved=f.open().frame_progress("owner",&id(first)).unwrap();
    assert_eq!(saved.confirmed_frames,0);assert_eq!(saved.outcome,Some(StoredOutcome::Interrupted));
}

#[test]
fn allocator_exhaustion_fails_closed_even_after_reopen(){
    let f=Fixture::new();drop(f.acquire());
    let conn=rusqlite::Connection::open(f.0.join("history.sqlite3")).unwrap();
    conn.execute("UPDATE owner_sequence SET last_owner=?1",[i64::MAX]).unwrap();
    drop(conn);
    for _ in 0..2 {
        assert!(matches!(HistoryOwner::acquire(&f.0),Err(HistoryError::Store(StoreError::Conflict))));
    }
}

struct Process(Child);
impl Drop for Process{fn drop(&mut self){let _=self.0.kill();let _=self.0.wait();}}
fn child(path:&Path){
    let owner=HistoryOwner::acquire(path).unwrap();let n=owner.owner().get();
    let admission=SessionAdmission::default();let probe=Arc::new(Probe::default());
    probe.drain.store(true,Ordering::Release);
    let (mut p,mut w)=start(owner,&admission,probe,|_|Ok(Sequence(1_000_000)));
    ready(&mut p,&mut w);
    wait(||{w.tick().unwrap();w.snapshot().is_some_and(|s|s.confirmed_frames>0)});
    let pause=p.set_paused(true).unwrap().unwrap().ticket();w.set_paused(pause,true).unwrap();
    let mut confirmed=0;
    wait(||{
        let state=w.tick().unwrap();
        if let Some(s)=w.snapshot() {
            if s.phase==OutputPhase::Paused && matches!(state,TrackingState::Recording(Some(v)) if v.revision==pause.revision() && v.confirmed_frames==s.confirmed_frames) {
                confirmed=s.confirmed_frames;return true;
            }
        }
        false
    });
    assert!(confirmed>0);
    std::fs::write(path.join("ready.tmp"),format!("{n} {confirmed}")).unwrap();
    std::fs::rename(path.join("ready.tmp"),path.join("ready")).unwrap();
    loop{thread::park();}
}
#[test]
fn managed_crash_child(){if let Some(dir)=std::env::var_os(CHILD_ENV){child(Path::new(&dir));}}

#[test]
fn killed_process_releases_os_lock_and_only_managed_prefix_is_recovered(){
    let f=Fixture::new();legacy(&mut f.open(),200);
    let mut process=Process(Command::new(std::env::current_exe().unwrap())
        .args(["--exact","managed_crash_child","--nocapture"]).env(CHILD_ENV,&f.0)
        .stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).spawn().unwrap());
    wait(||{
        assert!(process.0.try_wait().unwrap().is_none(),"child exited before witness");
        f.0.join("ready").exists()
    });
    let raw=std::fs::read_to_string(f.0.join("ready")).unwrap();
    let values=raw.split_whitespace().map(|s|s.parse::<u64>().unwrap()).collect::<Vec<_>>();
    let (owner,frames)=(values[0],values[1]);assert!(owner>200 && frames>0);
    assert!(matches!(HistoryOwner::acquire(&f.0),Err(HistoryError::Busy)));
    let active=f.open().frame_progress("owner",&id(owner)).unwrap();
    assert_eq!(active.confirmed_frames,frames);assert_eq!(active.outcome,None);
    process.0.kill().unwrap();assert!(!process.0.wait().unwrap().success());
    let recovered=reacquire(&f.0);
    assert_eq!(recovered.recovered(),1);assert_eq!(recovered.owner().get(),owner+1);
    let db=f.open();let saved=db.frame_progress("owner",&id(owner)).unwrap();
    assert_eq!(saved.confirmed_frames,frames);assert_eq!(saved.outcome,Some(StoredOutcome::Interrupted));
    assert_eq!(db.frame_progress("legacy","old").unwrap().outcome,None);
    drop(db);drop(recovered);
    assert_eq!(f.acquire().recovered(),0);
}
