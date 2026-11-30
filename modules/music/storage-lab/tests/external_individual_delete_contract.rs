use akula_music_storage::{StoreError,external::{ExternalHistory,Observation,report::history::{Field,Filter,PageRequest,RowKey,read_history,groups::{GroupRequest,read_groups}},writer::{ExternalWriter,Failure,State,maintenance::{ClearError,clear_history,delete_observation}}}};
use rusqlite::Connection;
use std::{fs,path::PathBuf,sync::atomic::{AtomicU64,Ordering},thread,time::{Duration,Instant,SystemTime,UNIX_EPOCH}};
static NEXT:AtomicU64=AtomicU64::new(0);
struct Fixture(PathBuf);
impl Fixture {
    fn new()->Self {
        let n=SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos();
        let dir=std::env::temp_dir().join(format!("akula-delete-one-{}-{n}-{}",std::process::id(),NEXT.fetch_add(1,Ordering::Relaxed)));
        fs::create_dir(&dir).unwrap();Self(dir)
    }
    fn path(&self)->PathBuf {self.0.join("external-history.sqlite3")}
    fn open(&self)->ExternalHistory {ExternalHistory::open(&self.path()).unwrap()}
}
impl Drop for Fixture {fn drop(&mut self){let _=fs::remove_dir_all(&self.0);}}
fn receipt(seq:i64)->Observation<'static> {
    Observation{seq,observed_at_ms:seq*5000,estimated_ms:4900,source:"player",title:"track",artist:"artist",album:"album"}
}
fn key(id:i64,seq:i64)->RowKey {RowKey{session_id:id,seq,observed_at_ms:seq*5000}}
fn filter()->Filter {Filter{lo_ms:0,hi_ms:100_000,source:None,field:Field::Any,search:String::new()}}

#[test]
fn deletion_is_scoped_exact_idempotent_and_fences_old_sequence() {
    let f=Fixture::new();let mut db=f.open();
    let id=db.begin("local").unwrap();let foreign=db.begin("other").unwrap();
    for seq in 1..=3 {db.append("local",id,receipt(seq)).unwrap();}
    db.append("other",foreign,receipt(1)).unwrap();
    assert!(!delete_observation(&f.0,"other",key(id,3)).unwrap());
    assert!(!delete_observation(&f.0,"local",RowKey{observed_at_ms:0,..key(id,3)}).unwrap());
    assert!(delete_observation(&f.0,"local",key(id,3)).unwrap());
    assert!(!delete_observation(&f.0,"local",key(id,3)).unwrap());
    assert!(matches!(db.append("local",id,receipt(3)),Err(StoreError::UnknownSession)));
    let p=read_history(&f.0,"local",PageRequest::first(filter(),10).unwrap()).unwrap();
    assert_eq!(p.entries.iter().map(|r|r.key.seq).collect::<Vec<_>>(),[2,1]);
    assert_eq!(db.totals("other",0,100_000).unwrap().observations,1);
    let next=db.begin("local").unwrap();assert!(next>id);
    assert!(db.append("local",next,receipt(1)).unwrap());
    assert_eq!(db.totals("local",0,100_000).unwrap().observations,3);
    drop(db);assert_eq!(clear_history(&f.0,"local").unwrap().observations_deleted,3);
    let conn=Connection::open(f.path()).unwrap();
    let retired:i64=conn.query_row("SELECT COUNT(*) FROM observation_retired_session",[],|r|r.get(0)).unwrap();
    assert_eq!(retired,0);
}

#[test]
fn deleting_middle_receipt_breaks_inferred_group_without_touching_other_rows() {
    let f=Fixture::new();let mut db=f.open();let id=db.begin("local").unwrap();
    for seq in 1..=5 {db.append("local",id,receipt(seq)).unwrap();}
    drop(db);
    assert!(delete_observation(&f.0,"local",key(id,3)).unwrap());
    let p=read_groups(&f.0,"local",GroupRequest::first(filter(),10).unwrap()).unwrap();
    assert_eq!(p.entries.len(),2);
    assert!(p.entries.iter().all(|g|g.observations==2 && g.estimated_ms==9800));
}

#[test]
fn legacy_v1_remains_readable_and_confirmed_delete_migrates_atomically() {
    let f=Fixture::new();let conn=Connection::open(f.path()).unwrap();
    conn.execute_batch(include_str!("../src/external/schema.sql")).unwrap();
    conn.execute_batch("INSERT INTO observation_session(scope) VALUES('local');
        INSERT INTO observation VALUES(1,1,5000,4900,'player','first','artist','album');
        INSERT INTO observation VALUES(1,2,10000,4900,'player','second','artist','album');").unwrap();
    let version=||conn.pragma_query_value(None,"user_version",|r|r.get::<_,i64>(0)).unwrap();
    assert_eq!(version(),1);
    assert_eq!(read_history(&f.0,"local",PageRequest::first(filter(),10).unwrap()).unwrap().entries.len(),2);
    assert!(!delete_observation(&f.0,"local",key(1,99)).unwrap());assert_eq!(version(),1);
    assert!(delete_observation(&f.0,"local",key(1,2)).unwrap());assert_eq!(version(),2);
    assert!(conn.execute("INSERT INTO observation VALUES(1,2,10000,4900,'player','second','artist','album')",[]).is_err());
    let p=read_history(&f.0,"local",PageRequest::first(filter(),10).unwrap()).unwrap();
    assert_eq!(p.entries.len(),1);assert_eq!(p.entries[0].title,"first");
    let mut db=f.open();let next=db.begin("local").unwrap();assert!(db.append("local",next,receipt(1)).unwrap());
}

#[test]
fn deletion_rolls_back_if_retirement_cannot_commit() {
    let f=Fixture::new();let mut db=f.open();let id=db.begin("local").unwrap();
    db.append("local",id,receipt(1)).unwrap();drop(db);
    let conn=Connection::open(f.path()).unwrap();
    conn.execute_batch("CREATE TRIGGER reject_retire BEFORE INSERT ON observation_retired_session BEGIN SELECT RAISE(ABORT,'retire blocked'); END;").unwrap();
    assert!(matches!(delete_observation(&f.0,"local",key(id,1)),Err(ClearError::Store(StoreError::Sql(_)))));
    assert_eq!(f.open().totals("local",0,100_000).unwrap().observations,1);
    drop(conn);
}

#[test]
fn absent_history_is_not_created_and_live_writer_blocks_mutation() {
    let f=Fixture::new();
    assert!(!delete_observation(&f.0,"local",key(1,1)).unwrap());
    assert!(!f.path().exists());
    assert!(matches!(delete_observation(&f.0,"local",key(0,1)),Err(ClearError::Store(StoreError::InvalidInput))));
    let mut writer=ExternalWriter::spawn(f.0.clone(),"local".into()).unwrap();
    let until=Instant::now()+Duration::from_secs(8);
    loop {if matches!(writer.state(),Some(State::Ready(_))){break;}
        assert!(Instant::now()<until);thread::sleep(Duration::from_millis(2));}
    assert!(matches!(delete_observation(&f.0,"local",key(1,1)),Err(ClearError::Owner(Failure::Busy))));
    writer.close();
    while !writer.join_finished().unwrap(){assert!(Instant::now()<until);thread::sleep(Duration::from_millis(2));}
}
