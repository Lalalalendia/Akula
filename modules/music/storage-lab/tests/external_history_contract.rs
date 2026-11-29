use akula_music_storage::{Store,StoreError,external::{ExternalHistory,ExternalTotals,Observation}};
use rusqlite::Connection;
use std::{path::PathBuf,sync::{Arc,Barrier,atomic::{AtomicU64,Ordering}},thread,time::{SystemTime,UNIX_EPOCH}};

static NEXT:AtomicU64=AtomicU64::new(0);
struct Fixture(PathBuf);
impl Fixture {
    fn new()->Self {
        let n=SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos();
        let dir=std::env::temp_dir().join(format!("akula-external-{}-{n}-{}",std::process::id(),NEXT.fetch_add(1,Ordering::Relaxed)));
        std::fs::create_dir(&dir).unwrap();
        Self(dir)
    }
    fn path(&self)->PathBuf {self.0.join("external.sqlite3")}
    fn open(&self)->ExternalHistory {ExternalHistory::open(&self.path()).unwrap()}
}
impl Drop for Fixture {
    fn drop(&mut self){let _=std::fs::remove_dir_all(&self.0);}
}
fn receipt(seq:i64,stamp:i64,ms:i64,title:&str)->Observation<'_> {
    Observation{seq,observed_at_ms:stamp,estimated_ms:ms,source:"external-player",title,artist:"artist",album:"album"}
}

#[test]
fn durable_commit_reopen_and_identical_retry() {
    let f=Fixture::new();
    let mut db=f.open();
    let id=db.begin("local").unwrap();
    let r=receipt(1,1000,4900,"first");
    assert!(db.append("local",id,r).unwrap());
    assert!(!db.append("local",id,r).unwrap());
    drop(db);
    let mut db=f.open();
    assert!(!db.append("local",id,r).unwrap());
    assert!(db.append("local",id,receipt(2,6000,4900,"first")).unwrap());
    let fresh=db.begin("local").unwrap();
    assert!(fresh>id);
    assert_eq!(db.totals("local",0,10_000).unwrap(),ExternalTotals{estimated_ms:9800,observations:2,distinct_labels:1});
}

#[test]
fn duplicate_conflicts_gaps_and_clock_regression_fail_closed() {
    let f=Fixture::new();let mut db=f.open();let id=db.begin("local").unwrap();
    let r=receipt(1,1000,4000,"a");
    assert!(db.append("local",id,r).unwrap());
    for conflicting in [
        Observation{estimated_ms:3999,..r},
        Observation{observed_at_ms:1001,..r},
        Observation{title:"b",..r},
        Observation{artist:"different",..r},
        Observation{album:"different",..r},
        Observation{source:"different",..r},
    ] {
        assert!(matches!(db.append("local",id,conflicting),Err(StoreError::Conflict)));
    }
    assert!(matches!(db.append("local",id,receipt(3,2000,1,"a")),Err(StoreError::Conflict)));
    assert!(matches!(db.append("local",id,receipt(2,999,1,"a")),Err(StoreError::Conflict)));
    assert!(db.append("local",id,receipt(2,2000,3000,"a")).unwrap());
    assert_eq!(db.totals("local",0,3000).unwrap().estimated_ms,7000);
}

#[test]
fn half_open_observation_buckets_and_metadata_identity() {
    let f=Fixture::new();let mut db=f.open();let a=db.begin("local").unwrap();
    let b=db.begin("local").unwrap();let day=86_400_000;
    db.append("local",a,receipt(1,day-1,3000,"a")).unwrap();
    db.append("local",a,receipt(2,day,4000,"a")).unwrap();
    db.append("local",a,receipt(3,day+1,2000,"b")).unwrap();
    db.append("local",b,receipt(1,day+1,1000,"a")).unwrap();
    db.append("local",b,Observation{artist:"other",..receipt(2,day+2,500,"a")}).unwrap();
    assert_eq!(db.totals("local",0,day).unwrap(),ExternalTotals{estimated_ms:3000,observations:1,distinct_labels:1});
    assert_eq!(db.totals("local",day,2*day).unwrap(),ExternalTotals{estimated_ms:7500,observations:4,distinct_labels:3});
    assert_eq!(db.totals("local",0,2*day).unwrap(),ExternalTotals{estimated_ms:10500,observations:5,distinct_labels:3});
    assert_eq!(db.totals("local",2*day,3*day).unwrap(),ExternalTotals::default());
}

#[test]
fn scopes_are_isolated_and_clear_fences_stale_sessions() {
    let f=Fixture::new();let mut db=f.open();
    let a=db.begin("a").unwrap();let b=db.begin("b").unwrap();
    let r=receipt(1,0,5000,"track");
    db.append("a",a,r).unwrap();db.append("b",b,r).unwrap();
    assert!(matches!(db.append("b",a,r),Err(StoreError::UnknownSession)));
    db.clear_scope("a").unwrap();
    assert_eq!(db.totals("a",0,1).unwrap(),ExternalTotals::default());
    assert_eq!(db.totals("b",0,1).unwrap().estimated_ms,5000);
    assert!(matches!(db.append("a",a,r),Err(StoreError::UnknownSession)));
    drop(db);
    let mut db=f.open();let c=db.begin("a").unwrap();
    assert!(c>a && c>b);
    assert!(matches!(db.append("a",a,receipt(2,1,1,"track")),Err(StoreError::UnknownSession)));
    assert!(db.append("a",c,r).unwrap());
}

#[test]
fn numeric_and_metadata_bounds_are_enforced_before_insert() {
    let f=Fixture::new();let mut db=f.open();let id=db.begin("local").unwrap();
    let r=receipt(1,1000,4000,"a");let long="x".repeat(2049);
    for invalid in [
        Observation{seq:0,..r},Observation{observed_at_ms:-1,..r},
        Observation{estimated_ms:0,..r},Observation{estimated_ms:8001,..r},
        Observation{title:" ",..r},Observation{source:"",..r},
        Observation{album:&long,..r},Observation{artist:"a\0b",..r},
    ] {
        assert!(matches!(db.append("local",id,invalid),Err(StoreError::InvalidInput)));
    }
    assert!(matches!(db.begin(" "),Err(StoreError::InvalidInput)));
    assert!(matches!(db.totals("local",10,10),Err(StoreError::InvalidInput)));
    assert_eq!(db.totals("local",0,2000).unwrap(),ExternalTotals::default());
    assert!(db.append("local",id,Observation{estimated_ms:8000,artist:"",album:"",..r}).unwrap());
}

#[test]
fn external_and_exact_database_formats_cannot_be_confused() {
    let f=Fixture::new();
    let exact=f.0.join("exact.sqlite3");
    drop(Store::open(&exact).unwrap());
    assert!(matches!(ExternalHistory::open(&exact),Err(StoreError::ForeignDatabase)));
    drop(f.open());
    assert!(matches!(Store::open(&f.path()),Err(StoreError::ForeignDatabase)));
    let foreign=f.0.join("foreign.sqlite3");
    let conn=Connection::open(&foreign).unwrap();
    conn.execute_batch("CREATE TABLE unrelated (id INTEGER); INSERT INTO unrelated VALUES(7);").unwrap();
    drop(conn);
    assert!(matches!(ExternalHistory::open(&foreign),Err(StoreError::ForeignDatabase)));
    let conn=Connection::open(&foreign).unwrap();
    assert_eq!(conn.query_row("SELECT id FROM unrelated",[],|row|row.get::<_,i64>(0)).unwrap(),7);
}

#[test]
fn concurrent_retry_has_only_one_durable_insert() {
    let f=Fixture::new();let mut db=f.open();let id=db.begin("local").unwrap();
    drop(db);
    let gate=Arc::new(Barrier::new(2));
    let mut handles=Vec::new();
    for _ in 0..2 {
        let path=f.path();let gate=gate.clone();
        handles.push(thread::spawn(move||{
            let mut db=ExternalHistory::open(&path).unwrap();
            gate.wait();
            db.append("local",id,receipt(1,10,5000,"track")).unwrap()
        }));
    }
    let inserted=handles.into_iter().map(|h|h.join().unwrap()).filter(|v|*v).count();
    assert_eq!(inserted,1);
    assert_eq!(f.open().totals("local",0,11).unwrap(),ExternalTotals{estimated_ms:5000,observations:1,distinct_labels:1});
}
