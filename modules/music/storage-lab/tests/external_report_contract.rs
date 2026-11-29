use akula_music_storage::{Store,StoreError,external::{ExternalHistory,ExternalTotals,Observation,report::{
    Bounds,PeriodTotals,Report,ReportError,read_report,worker::{ReportReader,ReaderError}
}}};
use rusqlite::{Connection,TransactionBehavior};
use std::{fs,path::PathBuf,sync::atomic::{AtomicU64,Ordering},thread,time::{Duration,Instant,SystemTime,UNIX_EPOCH}};

static NEXT:AtomicU64=AtomicU64::new(0);
struct Fixture(PathBuf);
impl Fixture {
    fn new()->Self {
        let n=SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos();
        let dir=std::env::temp_dir().join(format!("akula-external-report-{}-{n}-{}",std::process::id(),NEXT.fetch_add(1,Ordering::Relaxed)));
        fs::create_dir(&dir).unwrap();
        Self(dir)
    }
    fn path(&self)->PathBuf {self.0.join("external-history.sqlite3")}
    fn open(&self)->ExternalHistory {ExternalHistory::open(&self.path()).unwrap()}
    fn report(&self,scope:&str,b:Bounds)->Report {read_report(&self.0,scope,b).unwrap()}
}
impl Drop for Fixture {
    fn drop(&mut self){let _=fs::remove_dir_all(&self.0);}
}
fn bounds()->Bounds {Bounds{day_start_ms:70,week_start_ms:30,month_start_ms:50,end_ms:100}}
fn receipt(seq:i64,stamp:i64,ms:i64,title:&str)->Observation<'_> {
    Observation{seq,observed_at_ms:stamp,estimated_ms:ms,source:"player",title,artist:"artist",album:"album"}
}
fn total(ms:i64,n:i64,labels:i64)->ExternalTotals {ExternalTotals{estimated_ms:ms,observations:n,distinct_labels:labels}}
fn wait<T>(mut f:impl FnMut()->Option<T>)->T {
    let end=Instant::now()+Duration::from_secs(8);
    loop {
        if let Some(value)=f(){return value;}
        assert!(Instant::now()<end,"external report deadline");
        thread::sleep(Duration::from_millis(2));
    }
}

#[test]
fn missing_history_is_empty_without_creating_database_or_lock() {
    let f=Fixture::new();let r=f.report("local",bounds());
    assert!(!r.exists);
    assert_eq!(r.bounds,bounds());
    assert_eq!(r.totals,PeriodTotals::default());
    assert_eq!(fs::read_dir(&f.0).unwrap().count(),0);
}

#[test]
fn four_periods_match_individual_queries_with_independent_boundaries() {
    let f=Fixture::new();let mut db=f.open();
    let a=db.begin("local").unwrap();let b=db.begin("local").unwrap();let other=db.begin("other").unwrap();
    for (seq,stamp,ms,title) in [(1,0,100,"a"),(2,29,200,"a"),(3,30,300,"b"),(4,49,400,"a"),
        (5,50,500,"c"),(6,69,600,"a"),(7,70,700,"b"),(8,99,800,"c"),(9,100,900,"future")] {
        db.append("local",a,receipt(seq,stamp,ms,title)).unwrap();
    }
    db.append("local",b,receipt(1,90,1000,"a")).unwrap();
    db.append("other",other,receipt(1,80,8000,"unrelated")).unwrap();
    let r=f.report("local",bounds());
    assert!(r.exists);
    assert_eq!(r.totals,PeriodTotals{
        day:total(2500,3,3),week:total(4300,7,3),month:total(3600,5,3),all_time:total(4600,9,3)});
    for b in [bounds(),Bounds{week_start_ms:50,month_start_ms:30,..bounds()}] {
        let r=f.report("local",b).totals;
        assert_eq!(r.day,db.totals("local",b.day_start_ms,b.end_ms).unwrap());
        assert_eq!(r.week,db.totals("local",b.week_start_ms,b.end_ms).unwrap());
        assert_eq!(r.month,db.totals("local",b.month_start_ms,b.end_ms).unwrap());
        assert_eq!(r.all_time,db.totals("local",0,b.end_ms).unwrap());
    }
    assert_eq!(f.report("other",bounds()).totals.day,total(8000,1,1));
    assert_eq!(f.report("unknown",bounds()).totals,PeriodTotals::default());
}

#[test]
fn label_identity_and_distinct_counts_are_local_to_each_window() {
    let f=Fixture::new();let mut db=f.open();let a=db.begin("local").unwrap();
    db.append("local",a,receipt(1,10,100,"old")).unwrap();
    db.append("local",a,receipt(2,40,200,"week")).unwrap();
    db.append("local",a,receipt(3,60,300,"same")).unwrap();
    db.append("local",a,Observation{artist:"different",..receipt(4,75,400,"same")}).unwrap();
    db.append("local",a,Observation{source:"different",..receipt(5,80,500,"same")}).unwrap();
    let r=f.report("local",bounds()).totals;
    assert_eq!(r.day,total(900,2,2));
    assert_eq!(r.month,total(1200,3,3));
    assert_eq!(r.week,total(1400,4,4));
    assert_eq!(r.all_time,total(1500,5,5));
}

#[test]
fn invalid_bounds_and_scope_are_not_mistaken_for_empty_history() {
    let f=Fixture::new();let b=bounds();
    for invalid in [Bounds{day_start_ms:-1,..b},Bounds{week_start_ms:100,..b},
        Bounds{month_start_ms:101,..b},Bounds{end_ms:0,..b}] {
        assert!(matches!(read_report(&f.0,"local",invalid),Err(ReportError::Store(StoreError::InvalidInput))));
    }
    assert!(matches!(read_report(&f.0," ",b),Err(ReportError::Store(StoreError::InvalidInput))));
    assert!(matches!(read_report(&f.0.join("missing"),"local",b),Err(ReportError::Io(_))));
    assert_eq!(fs::read_dir(&f.0).unwrap().count(),0);
}

#[test]
fn exact_foreign_and_nonregular_databases_are_refused() {
    let f=Fixture::new();
    drop(Store::open(&f.path()).unwrap());
    assert!(matches!(read_report(&f.0,"local",bounds()),Err(ReportError::Store(StoreError::ForeignDatabase))));
    // The exact database is still valid.
    drop(Store::open(&f.path()).unwrap());
    let other=Fixture::new();
    let conn=Connection::open(other.path()).unwrap();
    conn.execute_batch("CREATE TABLE unrelated (id INTEGER); INSERT INTO unrelated VALUES(7);").unwrap();
    drop(conn);
    assert!(matches!(read_report(&other.0,"local",bounds()),Err(ReportError::Store(StoreError::ForeignDatabase))));
    let conn=Connection::open(other.path()).unwrap();
    assert_eq!(conn.query_row("SELECT id FROM unrelated",[],|r|r.get::<_,i64>(0)).unwrap(),7);
    let invalid=Fixture::new();fs::create_dir(invalid.path()).unwrap();
    assert!(matches!(read_report(&invalid.0,"local",bounds()),Err(ReportError::InvalidFile)));
}

#[test]
fn wal_reader_only_sees_committed_rows_and_does_not_block_active_writer() {
    let f=Fixture::new();let mut db=f.open();let a=db.begin("local").unwrap();
    db.append("local",a,receipt(1,70,1000,"a")).unwrap();
    let mut conn=Connection::open(f.path()).unwrap();
    let tx=conn.transaction_with_behavior(TransactionBehavior::Immediate).unwrap();
    tx.execute("INSERT INTO observation VALUES(?1,2,80,2000,'player','b','artist','album')",[a]).unwrap();
    let r=f.report("local",bounds()).totals;
    assert_eq!(r.day,total(1000,1,1));
    assert_eq!(r.all_time,r.day);
    tx.commit().unwrap();
    let r=f.report("local",bounds()).totals;
    assert_eq!(r.day,total(3000,2,2));
    assert_eq!(r.all_time,r.day);
}

#[test]
fn worker_admits_one_request_and_refreshes_after_commit() {
    let f=Fixture::new();
    let mut reader=ReportReader::spawn(f.0.clone(),"local".into()).unwrap();
    assert!(!reader.pending());
    assert!(reader.poll().unwrap().is_none());
    reader.request(bounds()).unwrap();
    assert!(reader.pending());
    assert_eq!(reader.request(bounds()),Err(ReaderError::Busy));
    let first=wait(||reader.poll().unwrap()).unwrap();
    assert!(!first.exists);
    assert!(!reader.pending());
    let mut db=f.open();let a=db.begin("local").unwrap();
    db.append("local",a,receipt(1,80,2000,"a")).unwrap();
    reader.request(bounds()).unwrap();
    let r=wait(||reader.poll().unwrap()).unwrap();
    assert_eq!(r.totals.day,total(2000,1,1));
    reader.request(Bounds{end_ms:0,..bounds()}).unwrap();
    assert!(matches!(wait(||reader.poll().unwrap()),Err(ReportError::Store(StoreError::InvalidInput))));
    reader.request(bounds()).unwrap();
    reader.close();
    assert_eq!(reader.request(bounds()),Err(ReaderError::Closed));
    assert_eq!(wait(||reader.poll().unwrap()).unwrap().totals.day,total(2000,1,1));
    wait(||reader.join_finished().unwrap().then_some(()));
}

#[test]
fn exclusive_ui_reader_keeps_admission_until_worker_teardown() {
    let f=Fixture::new();
    let mut reader=ReportReader::spawn_exclusive(f.0.clone(),"local".into()).unwrap();
    assert!(matches!(ReportReader::spawn_exclusive(f.0.clone(),"local".into()),Err(ReaderError::Busy)));
    reader.request(bounds()).unwrap();
    reader.close();
    assert!(!wait(||reader.poll().unwrap()).unwrap().exists);
    wait(||reader.join_finished().unwrap().then_some(()));
    let mut next=ReportReader::spawn_exclusive(f.0.clone(),"local".into()).unwrap();
    next.close();
    wait(||next.join_finished().unwrap().then_some(()));
    assert_eq!(fs::read_dir(&f.0).unwrap().count(),0);
}
