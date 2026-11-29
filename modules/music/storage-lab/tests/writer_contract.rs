use akula_music::{TrackKey, playback::{Player, Ticket, Track, Event}};
use akula_music_storage::{FrameReceipt, Store, StoreError, StoredOutcome};
use akula_music_storage::writer::{FrameSession, FrameWriter, WriterError, WriterState, WRITER_SLOTS};
use std::{num::NonZeroU64,path::PathBuf,sync::atomic::{AtomicU64,Ordering},thread,time::{Duration,Instant,SystemTime,UNIX_EPOCH}};
static NEXT:AtomicU64=AtomicU64::new(0);
struct Fixture(PathBuf);
impl Fixture {
    fn new()->Self {
        let n=SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos();
        let dir=std::env::temp_dir().join(format!("akula-frame-writer-{}-{n}-{}",std::process::id(),NEXT.fetch_add(1,Ordering::Relaxed)));
        std::fs::create_dir(&dir).unwrap(); Self(dir)
    }
    fn path(&self)->PathBuf {self.0.join("history.sqlite3")}
}
impl Drop for Fixture {fn drop(&mut self){let _=std::fs::remove_dir_all(&self.0);}}
fn load()->(Player,Ticket) {
    let mut p=Player::new(NonZeroU64::new(1).unwrap());
    let t=p.replace(vec![Track::new(TrackKey::new("local","track").unwrap(),180_000).unwrap()],0).unwrap().ticket();
    (p,t)
}
fn session(t:Ticket)->FrameSession {
    FrameSession{account:"owner".into(),id:"a".into(),track:TrackKey::new("local","track").unwrap(),
        duration_ms:180_000,load:t,sample_rate:48_000}
}
fn receipt(t:Ticket,frames:u64)->FrameReceipt {FrameReceipt{ticket:t,sample_rate:48_000,confirmed_frames:frames}}
fn wait(mut predicate:impl FnMut()->bool) {
    let deadline=Instant::now()+Duration::from_secs(8);
    while !predicate(){assert!(Instant::now()<deadline,"writer timeout");thread::sleep(Duration::from_millis(2));}
}
fn ready(w:&FrameWriter){wait(||matches!(w.state(),Some(WriterState::Committed(_))));}

#[test]
fn queue_ack_is_not_commit_and_final_receipt_survives_reopen() {
    let f=Fixture::new(); let (mut p,t)=load();
    let mut w=FrameWriter::spawn(f.path(),session(t)).unwrap(); ready(&w);
    let play=p.receive(t,Event::Ready).unwrap().unwrap().ticket();
    w.try_checkpoint(receipt(play,48_000)).unwrap();
    w.try_checkpoint(receipt(play,48_000)).unwrap();
    w.try_finish(receipt(play,96_000),StoredOutcome::Stopped).unwrap();
    assert!(matches!(w.try_checkpoint(receipt(play,100_000)),Err(WriterError::Closed)));
    wait(||w.join_finished().unwrap());
    let committed=Store::open(&f.path()).unwrap().frame_progress("owner","a").unwrap();
    assert_eq!(committed.confirmed_frames,96_000);
    assert_eq!(committed.outcome,Some(StoredOutcome::Stopped));
    assert_eq!(w.state(),Some(WriterState::Committed(committed)));
}

#[test]
fn locked_sqlite_bounds_queue_and_latest_cumulative_retry_catches_up() {
    let f=Fixture::new(); let (mut p,t)=load();
    let mut w=FrameWriter::spawn(f.path(),session(t)).unwrap(); ready(&w);
    let play=p.receive(t,Event::Ready).unwrap().unwrap().ticket();
    let mut blocker=rusqlite::Connection::open(f.path()).unwrap();
    let tx=blocker.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate).unwrap();
    let mut accepted=0;
    for n in 1..=64 {
        match w.try_checkpoint(receipt(play,n)) {
            Ok(())=>accepted+=1,
            Err(WriterError::Full)=>break,
            Err(e)=>panic!("unexpected writer state {e:?}"),
        }
    }
    assert!(accepted>=WRITER_SLOTS && accepted<=WRITER_SLOTS+1);
    let committed=w.state().unwrap();
    assert!(matches!(committed,WriterState::Committed(p) if p.confirmed_frames==0));
    // Release before the SQLite busy timeout; there is no waiting in enqueue.
    tx.commit().unwrap();
    wait(||match w.try_finish(receipt(play,1000),StoredOutcome::NaturalEnd) {
        Ok(())=>true,Err(WriterError::Full)=>false,Err(e)=>panic!("{e:?}"),
    });
    wait(||w.join_finished().unwrap());
    let committed=Store::open(&f.path()).unwrap().frame_progress("owner","a").unwrap();
    assert_eq!(committed.confirmed_frames,1000);
    assert_eq!(committed.outcome,Some(StoredOutcome::NaturalEnd));
}

#[test]
fn writer_refuses_to_adopt_an_existing_durable_id() {
    let f=Fixture::new();let (_,t)=load();
    let s=session(t);
    let mut db=Store::open(&f.path()).unwrap();
    db.begin_frames(&s.account,&s.id,&s.track,s.duration_ms,t,s.sample_rate).unwrap();
    db.checkpoint_frames("owner","a",receipt(t,123)).unwrap();
    drop(db);
    let mut w=FrameWriter::spawn(f.path(),s).unwrap();
    wait(||match w.join_finished(){
        Ok(false)=>false,Err(WriterError::Store(StoreError::Conflict))=>true,
        other=>panic!("expected conflict {other:?}"),
    });
    assert_eq!(w.state(),Some(WriterState::Failed));
    assert_eq!(Store::open(&f.path()).unwrap().frame_progress("owner","a").unwrap().confirmed_frames,123);
}

#[test]
fn stale_writer_receipt_fails_closed_without_finalizing_or_losing_committed_prefix() {
    let f=Fixture::new();let (mut p,t)=load();
    let mut w=FrameWriter::spawn(f.path(),session(t)).unwrap();ready(&w);
    let play=p.receive(t,Event::Ready).unwrap().unwrap().ticket();
    w.try_checkpoint(receipt(play,999)).unwrap();
    wait(||matches!(w.state(),Some(WriterState::Committed(p)) if p.confirmed_frames==999));
    w.try_checkpoint(receipt(t,1000)).unwrap();
    wait(||match w.join_finished(){
        Ok(false)=>false,Err(WriterError::Store(StoreError::Conflict))=>true,
        other=>panic!("expected conflict {other:?}"),
    });
    let committed=Store::open(&f.path()).unwrap().frame_progress("owner","a").unwrap();
    assert_eq!(committed.confirmed_frames,999);
    assert_eq!(committed.outcome,None);
}
