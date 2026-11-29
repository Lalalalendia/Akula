use akula_music_storage::external::{ExternalHistory,ExternalTotals,Observation,writer::{
    CommitPrefix,ExternalWriter,Failure,OwnedObservation,State,WriterError,WRITER_SLOTS}};
use rusqlite::{Connection,TransactionBehavior};
use std::{fs::{self,OpenOptions,TryLockError},path::PathBuf,sync::atomic::{AtomicU64,Ordering},
    thread,time::{Duration,Instant,SystemTime,UNIX_EPOCH}};

static NEXT:AtomicU64=AtomicU64::new(0);
struct Fixture(PathBuf);
impl Fixture {
    fn new()->Self {
        let n=SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos();
        let dir=std::env::temp_dir().join(format!("akula-external-writer-{}-{n}-{}",std::process::id(),NEXT.fetch_add(1,Ordering::Relaxed)));
        fs::create_dir(&dir).unwrap();
        Self(dir)
    }
    fn path(&self)->PathBuf {self.0.join("external-history.sqlite3")}
    fn open(&self)->ExternalHistory {ExternalHistory::open(&self.path()).unwrap()}
    fn spawn(&self)->ExternalWriter {ExternalWriter::spawn(self.0.clone(),"local".into()).unwrap()}
}
impl Drop for Fixture {
    fn drop(&mut self){let _=fs::remove_dir_all(&self.0);}
}
fn receipt(seq:i64)->OwnedObservation {
    OwnedObservation::new(Observation{seq,observed_at_ms:seq*5000,estimated_ms:4900,
        source:"player",title:"track",artist:"artist",album:"album"}).unwrap()
}
fn wait<T>(mut f:impl FnMut()->Option<T>)->T {
    let end=Instant::now()+Duration::from_secs(8);
    loop {
        if let Some(value)=f(){return value;}
        assert!(Instant::now()<end,"external writer deadline");
        thread::sleep(Duration::from_millis(2));
    }
}
fn ready(w:&ExternalWriter)->CommitPrefix {
    wait(||match w.state(){
        Some(State::Ready(p))=>Some(p),
        Some(State::Failed(p,e))=>panic!("open failed: {p:?} {e:?}"),
        _=>None,
    })
}
fn submit(w:&ExternalWriter,r:&OwnedObservation) {
    wait(||match w.try_append(r){
        Ok(())=>Some(()),
        Err(WriterError::Busy | WriterError::Full)=>None,
        Err(e)=>panic!("submit: {e:?}"),
    });
}
fn finished(w:&mut ExternalWriter)->State {
    wait(||w.join_finished().unwrap().then_some(()));
    w.state().unwrap()
}

#[test]
fn commit_acknowledgment_retry_close_and_reopen() {
    let f=Fixture::new();let mut w=f.spawn();
    let prefix=ready(&w);assert_eq!(prefix.seq,0);
    submit(&w,&receipt(1));submit(&w,&receipt(1));submit(&w,&receipt(2));
    w.close();
    assert_eq!(w.try_append(&receipt(3)),Err(WriterError::Closed));
    assert_eq!(finished(&mut w),State::Closed(CommitPrefix{seq:2,..prefix}));
    let total=f.open().totals("local",0,100_000).unwrap();
    assert_eq!(total,ExternalTotals{estimated_ms:9800,observations:2,distinct_labels:1});
    let mut next=f.spawn();let newer=ready(&next);
    assert!(newer.session.unwrap()>prefix.session.unwrap());
    next.close();assert_eq!(finished(&mut next),State::Closed(newer));
}

#[test]
fn blocked_sqlite_has_bounded_queue_and_no_false_commit_ack() {
    let f=Fixture::new();let mut w=f.spawn();let prefix=ready(&w);
    let mut blocker=Connection::open(f.path()).unwrap();
    let tx=blocker.transaction_with_behavior(TransactionBehavior::Immediate).unwrap();
    let mut accepted=0i64;
    for seq in 1..=(WRITER_SLOTS as i64+2) {
        let r=receipt(seq);
        let result=wait(||match w.try_append(&r){
            Err(WriterError::Busy)=>None,
            other=>Some(other),
        });
        match result {
            Ok(())=>accepted+=1,
            Err(WriterError::Full)=>break,
            Err(e)=>panic!("queue: {e:?}"),
        }
    }
    assert!(accepted>=WRITER_SLOTS as i64 && accepted<=WRITER_SLOTS as i64+1);
    assert_eq!(w.state(),Some(State::Ready(prefix)));
    w.close();assert!(!w.join_finished().unwrap());
    tx.commit().unwrap();drop(blocker);
    assert_eq!(finished(&mut w),State::Closed(CommitPrefix{seq:accepted,..prefix}));
    assert_eq!(f.open().totals("local",0,100_000).unwrap().observations,accepted);
}

#[test]
fn sequence_gap_stops_at_durable_prefix() {
    let f=Fixture::new();let mut w=f.spawn();let prefix=ready(&w);
    submit(&w,&receipt(1));submit(&w,&receipt(3));
    w.close();
    assert_eq!(finished(&mut w),State::Failed(CommitPrefix{seq:1,..prefix},Failure::Database));
    assert_eq!(f.open().totals("local",0,100_000).unwrap().estimated_ms,4900);
}

#[test]
fn second_owner_is_refused_and_detached_writer_retains_lock_until_drain() {
    let f=Fixture::new();let w=f.spawn();let prefix=ready(&w);
    let mut other=f.spawn();
    assert_eq!(finished(&mut other),State::Failed(CommitPrefix::default(),Failure::Busy));
    let mut blocker=Connection::open(f.path()).unwrap();
    let tx=blocker.transaction_with_behavior(TransactionBehavior::Immediate).unwrap();
    submit(&w,&receipt(1));drop(w);
    let lock=OpenOptions::new().read(true).write(true).open(f.0.join("external-history.owner.lock")).unwrap();
    assert!(matches!(lock.try_lock(),Err(TryLockError::WouldBlock)));
    tx.commit().unwrap();drop(blocker);
    // Acquire the exact same lock only after the actual SQLite owner exits.
    wait(||match lock.try_lock(){
        Ok(())=>Some(()),Err(TryLockError::WouldBlock)=>None,
        Err(e)=>panic!("lock: {e:?}"),
    });
    assert_eq!(f.open().totals("local",0,100_000).unwrap().estimated_ms,4900);
    drop(lock);
    let mut next=f.spawn();let current=ready(&next);
    assert!(current.session.unwrap()>prefix.session.unwrap());
    next.close();assert_eq!(finished(&mut next),State::Closed(current));
}

#[test]
fn raw_clear_fences_an_old_worker_and_no_session_is_readopted() {
    let f=Fixture::new();let mut w=f.spawn();let prefix=ready(&w);
    submit(&w,&receipt(1));
    wait(||matches!(w.state(),Some(State::Ready(p)) if p.seq==1).then_some(()));
    f.open().clear_scope("local").unwrap();
    submit(&w,&receipt(2));w.close();
    assert_eq!(finished(&mut w),State::Failed(CommitPrefix{seq:1,..prefix},Failure::Database));
    assert_eq!(f.open().totals("local",0,100_000).unwrap(),ExternalTotals::default());
}

#[test]
fn bad_directory_and_invalid_receipt_are_refused() {
    let f=Fixture::new();
    assert!(matches!(ExternalWriter::spawn(f.0.clone()," ".into()),Err(WriterError::InvalidScope)));
    let mut w=ExternalWriter::spawn(f.0.join("missing"),"local".into()).unwrap();
    assert_eq!(finished(&mut w),State::Failed(CommitPrefix::default(),Failure::Io));
    let invalid=Observation{seq:1,observed_at_ms:0,estimated_ms:8001,source:"a",title:"b",artist:"",album:""};
    assert!(OwnedObservation::new(invalid).is_err());
    let huge="x".repeat(2049);
    assert!(OwnedObservation::new(Observation{estimated_ms:1,title:&huge,..invalid}).is_err());
    assert!(!f.path().exists());
}

#[path="external_writer/maintenance.rs"] mod maintenance;
