use akula_music::{TrackKey, playback::{Event, Player, Ticket, Track}};
use akula_music_storage::{FrameReceipt, FrameTotals, Store, StoreError, StoredOutcome, Totals};
use std::{num::NonZeroU64, path::PathBuf, sync::atomic::{AtomicU64, Ordering}, time::{SystemTime, UNIX_EPOCH}};

static NEXT:AtomicU64=AtomicU64::new(0);
struct Fixture(PathBuf);
impl Fixture {
    fn new()->Self {
        let n=SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos();
        let dir=std::env::temp_dir().join(format!("akula-frames-{}-{n}-{}",std::process::id(),NEXT.fetch_add(1,Ordering::Relaxed)));
        std::fs::create_dir(&dir).unwrap();
        Self(dir)
    }
    fn path(&self)->PathBuf { self.0.join("history.sqlite3") }
    fn open(&self)->Store { Store::open(&self.path()).unwrap() }
}
impl Drop for Fixture {
    fn drop(&mut self) { let _=std::fs::remove_dir_all(&self.0); }
}

fn key()->TrackKey { TrackKey::new("local","track").unwrap() }
fn load(owner:u64)->(Player,Ticket) {
    let mut p=Player::new(NonZeroU64::new(owner).unwrap());
    let t=p.replace(vec![Track::new(key(),180_000).unwrap()],0).unwrap().ticket();
    (p,t)
}
fn receipt(ticket:Ticket,frames:u64)->FrameReceipt {
    FrameReceipt{ticket,sample_rate:48_000,confirmed_frames:frames}
}
fn begin(db:&mut Store,id:&str,owner:u64)->(Player,Ticket) {
    let (p,t)=load(owner);
    assert!(db.begin_frames("owner",id,&key(),180_000,t,48_000).unwrap());
    (p,t)
}

#[test]
fn exact_retry_and_revision_fencing_preserve_cumulative_frames() {
    let f=Fixture::new(); let mut db=f.open();
    let (mut p,t)=begin(&mut db,"a",1);
    let initial=db.frame_progress("owner","a").unwrap();
    assert_eq!(initial.confirmed_frames,0);
    assert!(!db.begin_frames("owner","a",&key(),180_000,t,48_000).unwrap());
    let play=p.receive(t,Event::Ready).unwrap().unwrap().ticket();
    let one=db.checkpoint_frames("owner","a",receipt(play,100_001)).unwrap();
    assert_eq!(one.listened_ms(),2083);
    assert_eq!(db.checkpoint_frames("owner","a",receipt(play,100_001)).unwrap(),one);
    assert!(matches!(db.checkpoint_frames("owner","a",receipt(t,200_000)),Err(StoreError::Conflict)));
    assert!(matches!(db.checkpoint_frames("owner","a",receipt(play,100_000)),Err(StoreError::Conflict)));
    let seek=p.seek(50_000).unwrap().ticket();
    let after=db.checkpoint_frames("owner","a",receipt(seek,100_001)).unwrap();
    assert_eq!(after.revision,seek.revision());
    assert_eq!(after.listened_ms(),one.listened_ms());
    assert!(db.checkpoint_frames("owner","a",receipt(play,150_000)).is_err());
    let next=p.receive(seek,Event::Seeked{position_ms:50_000}).unwrap().unwrap().ticket();
    let last=db.checkpoint_frames("owner","a",receipt(next,100_049)).unwrap();
    assert_eq!(last.listened_ms(),2084);
    drop(db);
    assert_eq!(f.open().frame_progress("owner","a").unwrap(),last);
}

#[test]
fn owner_account_session_rate_and_numeric_bounds_fail_closed() {
    let f=Fixture::new(); let mut db=f.open();
    let (mut p,t)=begin(&mut db,"a",1);
    let (_,foreign)=load(2);
    assert!(matches!(db.checkpoint_frames("other","a",receipt(t,1)),Err(StoreError::UnknownSession)));
    assert!(matches!(db.checkpoint_frames("owner","a",receipt(foreign,1)),Err(StoreError::Conflict)));
    let stop=p.stop().unwrap().ticket();
    assert!(db.checkpoint_frames("owner","a",receipt(stop,1)).is_err());
    assert!(db.checkpoint_frames("owner","a",receipt(t,u64::MAX)).is_err());
    assert!(db.checkpoint_frames("owner","a",FrameReceipt{sample_rate:44_100,..receipt(t,1)}).is_err());
    assert!(db.begin_frames("owner","same-ticket",&key(),180_000,t,48_000).is_err());
    assert!(db.begin_frames("other","cross-account-ticket",&key(),180_000,t,48_000).is_err());
    let (_,big)=load(u64::MAX);
    assert!(db.begin_frames("owner","large",&key(),180_000,big,48_000).is_err());
    assert_eq!(db.frame_progress("owner","a").unwrap().confirmed_frames,0);
    assert!(matches!(db.frame_progress("owner","same-ticket"),Err(StoreError::UnknownSession)));
}

#[test]
fn terminal_receipt_and_outcome_are_atomic_and_retry_safe() {
    let f=Fixture::new(); let mut db=f.open();
    let (mut p,t)=begin(&mut db,"a",1);
    let play=p.receive(t,Event::Ready).unwrap().unwrap().ticket();
    db.checkpoint_frames("owner","a",receipt(play,48_000)).unwrap();
    assert!(db.finish("owner","a",StoredOutcome::NaturalEnd).is_err());
    let value=receipt(play,96_001);
    let end=db.finish_frames("owner","a",value,StoredOutcome::Stopped).unwrap();
    assert_eq!(end.outcome,Some(StoredOutcome::Stopped));
    assert_eq!(end.listened_ms(),2_000);
    drop(db); let mut db=f.open();
    assert_eq!(db.frame_progress("owner","a").unwrap(),end);
    assert_eq!(db.finish_frames("owner","a",value,StoredOutcome::Stopped).unwrap(),end);
    assert_eq!(db.checkpoint_frames("owner","a",value).unwrap(),end);
    assert!(db.finish_frames("owner","a",value,StoredOutcome::NaturalEnd).is_err());
    assert!(db.checkpoint_frames("owner","a",receipt(play,100_000)).is_err());
    assert_eq!(db.frame_progress("owner","a").unwrap(),end);
}

#[test]
fn interval_and_frame_modes_cannot_mix_even_without_prior_audio() {
    let f=Fixture::new(); let mut db=f.open();
    let (_,t)=begin(&mut db,"frame",1);
    assert!(db.begin("owner","frame",&key(),180_000).is_err());
    assert!(db.checkpoint("owner","frame",1,1000,2000).is_err());
    assert!(matches!(db.progress("owner","frame"),Err(StoreError::UnknownSession)));
    db.begin("owner","interval",&key(),180_000).unwrap();
    let (_,other)=load(2);
    assert!(db.begin_frames("owner","interval",&key(),180_000,other,48_000).is_err());
    assert!(db.checkpoint_frames("owner","interval",receipt(other,48_000)).is_err());
    db.checkpoint("owner","interval",1,0,1000).unwrap();
    db.checkpoint_frames("owner","frame",receipt(t,48_000)).unwrap();
    assert_eq!(db.totals("owner",0,10_000).unwrap(),Totals{wall_ms:1000,track_audio_ms:1000});
    assert_eq!(db.frame_totals("owner").unwrap().listened_ms,1000);
}

#[test]
fn interrupted_recovery_and_account_clear_do_not_invent_frames() {
    let f=Fixture::new(); let mut db=f.open();
    let (_,t)=begin(&mut db,"a",1);
    db.checkpoint_frames("owner","a",receipt(t,12_345)).unwrap();
    assert!(matches!(db.clear_account("owner"),Err(StoreError::ActiveSession)));
    drop(db); let mut db=f.open();
    assert_eq!(db.frame_progress("owner","a").unwrap().outcome,None);
    assert!(db.finish("owner","a",StoredOutcome::Interrupted).unwrap());
    let end=db.frame_progress("owner","a").unwrap();
    assert_eq!(end.confirmed_frames,12_345);
    assert_eq!(end.outcome,Some(StoredOutcome::Interrupted));
    assert_eq!(db.clear_account("owner").unwrap(),1);
    assert!(matches!(db.frame_progress("owner","a"),Err(StoreError::UnknownSession)));
}

#[test]
fn two_connections_cannot_regress_or_duplicate_cumulative_progress() {
    let f=Fixture::new(); let mut a=f.open(); let mut b=f.open();
    let (_,t)=begin(&mut a,"a",1);
    let first=a.checkpoint_frames("owner","a",receipt(t,48_000)).unwrap();
    assert_eq!(b.checkpoint_frames("owner","a",receipt(t,48_000)).unwrap(),first);
    let high=b.checkpoint_frames("owner","a",receipt(t,96_000)).unwrap();
    assert!(a.checkpoint_frames("owner","a",receipt(t,60_000)).is_err());
    assert_eq!(a.frame_progress("owner","a").unwrap(),high);
}

#[test]
fn lifetime_totals_distinguish_repeats_qualified_tracks_and_short_tracks() {
    let f=Fixture::new(); let mut db=f.open();
    for (id,owner,frames,duration,track) in [
        ("a",1,48_000*30,180_000,"same"),
        ("b",2,48_000*40,180_000,"same"),
        ("c",3,48_000*29,180_000,"partial"),
        ("d",4,48_000*5,5_000,"short"),
        ("e",5,0,180_000,"empty")
    ] {
        let (_,t)=load(owner);
        db.begin_frames("owner",id,&TrackKey::new("local",track).unwrap(),duration,t,48_000).unwrap();
        db.checkpoint_frames("owner",id,receipt(t,frames)).unwrap();
    }
    let (_,t)=load(6);
    db.begin_frames("other","f",&key(),180_000,t,48_000).unwrap();
    db.checkpoint_frames("other","f",receipt(t,48_000*60)).unwrap();
    assert_eq!(db.frame_totals("owner").unwrap(),FrameTotals {
        listened_ms:104_000,sessions_with_audio:4,qualified_sessions:3,qualified_tracks:2,
    });
    assert_eq!(db.frame_totals("missing").unwrap(),FrameTotals::default());
}

#[test]
fn v1_migration_preserves_existing_intervals_and_closed_outcomes() {
    let f=Fixture::new();
    let conn=rusqlite::Connection::open(f.path()).unwrap();
    conn.execute_batch(include_str!("../src/schema.sql")).unwrap();
    conn.execute("INSERT INTO session VALUES('legacy','owner','local','old',180000,NULL)",[]).unwrap();
    conn.execute("INSERT INTO segment VALUES('legacy',1,1000,2500)",[]).unwrap();
    conn.execute("UPDATE session SET outcome='stopped' WHERE id='legacy'",[]).unwrap();
    drop(conn);
    let mut db=f.open();
    assert_eq!(db.progress("owner","legacy").unwrap().track_audio_ms,1500);
    assert_eq!(db.progress("owner","legacy").unwrap().outcome,Some(StoredOutcome::Stopped));
    let (_,t)=begin(&mut db,"a",1);
    db.checkpoint_frames("owner","a",receipt(t,48_000)).unwrap();
    assert_eq!(db.totals("owner",0,10_000).unwrap().wall_ms,1500);
    assert_eq!(db.frame_totals("owner").unwrap().listened_ms,1000);
    drop(db);
    let conn=rusqlite::Connection::open(f.path()).unwrap();
    assert_eq!(conn.query_row("PRAGMA user_version",[],|r|r.get::<_,i64>(0)).unwrap(),3);
}


#[test]
fn rejected_frame_receipts_and_begin_conflicts_leave_committed_history_intact() {
    let f=Fixture::new();
    let mut db=f.open();
    let (_,t)=begin(&mut db,"a",1);
    let initial=db.checkpoint_frames("owner","a",receipt(t,480)).unwrap();
    let (_,foreign)=load(2);
    assert!(matches!(db.begin_frames("owner","a",&key(),180_000,foreign,48_000),Err(StoreError::Conflict)));
    assert!(matches!(db.begin_frames("owner","a",&key(),180_001,t,48_000),Err(StoreError::Conflict)));
    assert!(matches!(db.finish_frames("owner","a",receipt(foreign,960),StoredOutcome::Stopped),Err(StoreError::Conflict)));
    assert!(matches!(db.finish_frames("owner","a",receipt(t,479),StoredOutcome::Stopped),Err(StoreError::Conflict)));
    assert_eq!(db.frame_progress("owner","a").unwrap(),initial);
    drop(db);
    assert_eq!(f.open().frame_progress("owner","a").unwrap(),initial);
}
