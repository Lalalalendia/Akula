use super::{HistoryOwner,HistoryError};
use crate::{FrameReceipt,Store,StoredOutcome,writer::{FrameSession,FrameWriter,WriterState}};
use akula_music::{TrackKey,playback::{Player,Track}};
use std::{path::PathBuf,thread,time::{Duration,Instant,SystemTime,UNIX_EPOCH}};

struct Fixture(PathBuf);
impl Fixture {
    fn new()->Self {
        let n=SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos();
        let path=std::env::temp_dir().join(format!("akula-writer-lease-{}-{n}",std::process::id()));
        std::fs::create_dir(&path).unwrap();
        Self(path)
    }
}
impl Drop for Fixture {
    fn drop(&mut self){let _=std::fs::remove_dir_all(&self.0);}
}
fn wait(mut predicate:impl FnMut()->bool) {
    let deadline=Instant::now()+Duration::from_secs(8);
    while !predicate(){
        assert!(Instant::now()<deadline,"writer lease timeout");
        thread::sleep(Duration::from_millis(2));
    }
}

#[test]
fn detached_writer_retains_os_lock_until_accepted_commit_drains() {
    let f=Fixture::new();
    let owner=HistoryOwner::acquire(&f.0).unwrap();
    let id=owner.lease.session_id();
    let database=owner.lease.database.clone();
    let track=TrackKey::new("local","witness").unwrap();
    let mut p=Player::new(owner.owner());
    let load=p.replace(vec![Track::new(track.clone(),180_000).unwrap()],0).unwrap().ticket();
    let session=FrameSession{account:"owner".into(),id:id.clone(),track,duration_ms:180_000,load,sample_rate:8_000};
    let writer=FrameWriter::spawn_managed(owner.lease.clone(),session).unwrap();
    wait(||matches!(writer.state(),Some(WriterState::Committed(_))));
    let mut blocker=rusqlite::Connection::open(&database).unwrap();
    let tx=blocker.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate).unwrap();
    writer.try_checkpoint(FrameReceipt{ticket:load,sample_rate:8_000,confirmed_frames:123}).unwrap();
    // No audio owner exists. Only the detached SQLite owner can retain this lease.
    drop(writer);drop(owner);
    assert!(matches!(HistoryOwner::acquire(&f.0),Err(HistoryError::Busy)));
    tx.commit().unwrap();drop(blocker);
    let mut next=None;
    wait(||match HistoryOwner::acquire(&f.0){
        Ok(h)=>{next=Some(h);true},
        Err(HistoryError::Busy)=>false,
        Err(e)=>panic!("{e:?}"),
    });
    let next=next.unwrap();
    assert_eq!(next.recovered(),1);
    let db=Store::open(&database).unwrap();
    let saved=db.frame_progress("owner",&id).unwrap();
    assert_eq!(saved.confirmed_frames,123);
    assert_eq!(saved.outcome,Some(StoredOutcome::Interrupted));
}
