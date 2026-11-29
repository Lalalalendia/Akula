use akula_music_storage::{Store,StoreError,external::{ExternalHistory,Observation,report::{ReportError,
    history::{Field,Filter,HistoryPage,MAX_PAGE,MAX_SEARCH_BYTES,PageRequest,RowKey,read_history},
    worker::{ReportReader,ReaderError}
}}};
use rusqlite::{Connection,TransactionBehavior};
use std::{fs,path::PathBuf,sync::atomic::{AtomicU64,Ordering},thread,time::{Duration,Instant,SystemTime,UNIX_EPOCH}};

static NEXT:AtomicU64=AtomicU64::new(0);
struct Fixture(PathBuf);
impl Fixture {
    fn new()->Self {
        let n=SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos();
        let dir=std::env::temp_dir().join(format!("akula-external-pages-{}-{n}-{}",std::process::id(),NEXT.fetch_add(1,Ordering::Relaxed)));
        fs::create_dir(&dir).unwrap();
        Self(dir)
    }
    fn path(&self)->PathBuf {self.0.join("external-history.sqlite3")}
    fn open(&self)->ExternalHistory {ExternalHistory::open(&self.path()).unwrap()}
    fn page(&self,scope:&str,r:PageRequest)->HistoryPage {read_history(&self.0,scope,r).unwrap()}
}
impl Drop for Fixture {
    fn drop(&mut self){let _=fs::remove_dir_all(&self.0);}
}
fn filter()->Filter {Filter{lo_ms:10,hi_ms:100,source:None,field:Field::Any,search:String::new()}}
fn first(limit:usize)->PageRequest {PageRequest::first(filter(),limit).unwrap()}
fn receipt(seq:i64,at:i64,title:&str)->Observation<'_> {
    Observation{seq,observed_at_ms:at,estimated_ms:4900,source:"player",title,artist:"artist",album:"album"}
}
fn wait<T>(mut f:impl FnMut()->Option<T>)->T {
    let end=Instant::now()+Duration::from_secs(8);
    loop {
        if let Some(value)=f(){return value;}
        assert!(Instant::now()<end,"history page deadline");
        thread::sleep(Duration::from_millis(2));
    }
}

#[test]
fn absent_history_and_invalid_request_are_distinct() {
    let f=Fixture::new();let r=first(10);
    let p=f.page("local",r.clone());
    assert!(!p.exists);assert!(p.entries.is_empty());assert!(p.next_request().is_none());
    for bad in [Filter{lo_ms:-1,..filter()},Filter{hi_ms:10,..filter()},
        Filter{search:"x".repeat(MAX_SEARCH_BYTES+1),..filter()},
        Filter{search:"x\0y".into(),..filter()},Filter{source:Some(" ".into()),..filter()}] {
        assert!(matches!(PageRequest::first(bad,10),Err(ReportError::Store(StoreError::InvalidInput))));
    }
    for limit in [0,MAX_PAGE+1] {
        assert!(matches!(PageRequest::first(filter(),limit),Err(ReportError::Store(StoreError::InvalidInput))));
    }
    assert!(matches!(read_history(&f.0," ",r),Err(ReportError::Store(StoreError::InvalidInput))));
    assert_eq!(fs::read_dir(&f.0).unwrap().count(),0);
}

#[test]
fn strict_cursor_orders_equal_timestamps_across_sessions_and_keeps_scope() {
    let f=Fixture::new();let mut db=f.open();
    let a=db.begin("local").unwrap();let b=db.begin("local").unwrap();let other=db.begin("other").unwrap();
    db.append("local",a,receipt(1,9,"before")).unwrap();
    for seq in 2..=4 {db.append("local",a,receipt(seq,10,"a")).unwrap();}
    for seq in 1..=4 {db.append("local",b,receipt(seq,10,"b")).unwrap();}
    db.append("local",b,receipt(5,100,"future")).unwrap();
    db.append("other",other,receipt(1,10,"outside")).unwrap();
    let mut next=Some(first(2));let mut keys=Vec::new();let mut sizes=Vec::new();
    while let Some(request)=next {
        assert_eq!(request.filter(),&filter());assert_eq!(request.limit(),2);
        let page=f.page("local",request);
        assert!(page.exists);assert!(page.entries.iter().all(|r|r.estimated_ms==4900));
        next=page.next_request();sizes.push(page.entries.len());
        keys.extend(page.entries.iter().map(|r|r.key));
        assert!(sizes.len()<=4);
    }
    assert_eq!(sizes,vec![2,2,2,1]);
    let expected=[(b,4),(b,3),(b,2),(b,1),(a,4),(a,3),(a,2)].map(|(session_id,seq)|
        RowKey{observed_at_ms:10,session_id,seq});
    assert_eq!(keys,expected);
    assert_eq!(f.page("other",first(10)).entries.len(),1);
}

#[test]
fn literal_search_by_field_and_exact_source() {
    let f=Fixture::new();let mut db=f.open();let a=db.begin("local").unwrap();
    for r in [
        Observation{artist:"Alpha",..receipt(1,20,"one %_")},
        Observation{album:"alpha album",..receipt(2,21,"two")},
        Observation{source:"other",..receipt(3,22,"ALPHA title")},
        receipt(4,23,"Музыка"),
        receipt(5,24,"x' OR 1=1 --"),
    ] {db.append("local",a,r).unwrap();}
    let names=|field,search:&str,source:Option<&str>| {
        let r=PageRequest::first(Filter{field,search:search.into(),source:source.map(str::to_owned),..filter()},10).unwrap();
        f.page("local",r).entries.into_iter().map(|r|r.title).collect::<Vec<_>>()
    };
    assert_eq!(names(Field::Any,"aLpHa",None),["ALPHA title","two","one %_"]);
    assert_eq!(names(Field::Artist,"alpha",None),["one %_"]);
    assert_eq!(names(Field::Album,"ALPHA",None),["two"]);
    assert_eq!(names(Field::Track,"alpha",Some("other")),["ALPHA title"]);
    assert!(names(Field::Track,"alpha",Some("Other")).is_empty());
    assert_eq!(names(Field::Any,"%_",None),["one %_"]);
    assert_eq!(names(Field::Track,"Музыка",None),["Музыка"]);
    assert!(names(Field::Track,"музыка",None).is_empty());
    assert_eq!(names(Field::Any,"' OR 1=1 --",None),["x' OR 1=1 --"]);
    assert!(names(Field::Any,"' OR 2=2 --",None).is_empty());
}

#[test]
fn concurrent_newer_receipts_require_refresh_and_backdated_rows_may_enter_later_pages() {
    let f=Fixture::new();let mut db=f.open();let a=db.begin("local").unwrap();
    for seq in 1..=4 {db.append("local",a,receipt(seq,seq*10,"a")).unwrap();}
    let page=f.page("local",first(2));
    assert_eq!(page.entries.iter().map(|r|r.key.seq).collect::<Vec<_>>(),[4,3]);
    let next=page.next_request().unwrap();
    db.append("local",a,receipt(5,50,"new")).unwrap();
    let b=db.begin("local").unwrap();db.append("local",b,receipt(1,25,"backdated")).unwrap();
    let page2=f.page("local",next);
    assert_eq!(page2.entries.iter().map(|r|r.key.observed_at_ms).collect::<Vec<_>>(),[25,20]);
    let page3=f.page("local",page2.next_request().unwrap());
    assert_eq!(page3.entries.len(),1);assert_eq!(page3.entries[0].key.observed_at_ms,10);
    assert!(page3.next_request().is_none());
    assert_eq!(f.page("local",first(2)).entries[0].title,"new");
    db.clear_scope("local").unwrap();
    assert!(f.page("local",page2.next_request().unwrap()).entries.is_empty());
    assert!(f.page("local",first(2)).entries.is_empty());
}

#[test]
fn wal_pages_only_read_committed_receipts() {
    let f=Fixture::new();let mut db=f.open();let a=db.begin("local").unwrap();
    db.append("local",a,receipt(1,20,"a")).unwrap();
    let mut conn=Connection::open(f.path()).unwrap();
    let tx=conn.transaction_with_behavior(TransactionBehavior::Immediate).unwrap();
    tx.execute("INSERT INTO observation VALUES(?1,2,30,2000,'player','b','artist','album')",[a]).unwrap();
    let before=f.page("local",first(10));
    assert_eq!(before.entries.len(),1);assert_eq!(before.entries[0].title,"a");
    tx.commit().unwrap();
    let after=f.page("local",first(10));
    assert_eq!(after.entries.len(),2);assert_eq!(after.entries[0].title,"b");
}

#[test]
fn foreign_database_and_oversized_raw_metadata_are_refused() {
    let f=Fixture::new();drop(Store::open(&f.path()).unwrap());
    assert!(matches!(read_history(&f.0,"local",first(10)),Err(ReportError::Store(StoreError::ForeignDatabase))));
    drop(Store::open(&f.path()).unwrap());
    let other=Fixture::new();let mut db=other.open();let id=db.begin("local").unwrap();drop(db);
    let conn=Connection::open(other.path()).unwrap();
    conn.execute("INSERT INTO observation VALUES(?1,1,20,1000,'player',?2,'artist','album')",
        rusqlite::params![id,"x".repeat(2049)]).unwrap();
    drop(conn);
    assert!(matches!(read_history(&other.0,"local",first(10)),Err(ReportError::Store(StoreError::Sql(_)))));
}

#[test]
fn exclusive_history_reader_uses_shared_lease_and_one_outstanding_page() {
    let f=Fixture::new();let mut db=f.open();let a=db.begin("local").unwrap();
    for seq in 1..=3 {db.append("local",a,receipt(seq,20,"a")).unwrap();}
    let mut reader=ReportReader::spawn_exclusive_history(f.0.clone(),"local".into()).unwrap();
    assert!(matches!(ReportReader::spawn_exclusive_dashboard(f.0.clone(),"local".into()),Err(ReaderError::Busy)));
    assert!(matches!(ReportReader::spawn_exclusive(f.0.clone(),"local".into()),Err(ReaderError::Busy)));
    reader.request(first(2)).unwrap();assert!(reader.pending());
    assert_eq!(reader.request(first(2)),Err(ReaderError::Busy));
    let p=wait(||reader.poll().unwrap()).unwrap();
    assert_eq!(p.entries.len(),2);assert!(!reader.pending());
    reader.request(p.next_request().unwrap()).unwrap();reader.close();
    assert_eq!(reader.request(first(2)),Err(ReaderError::Closed));
    let p=wait(||reader.poll().unwrap()).unwrap();
    assert_eq!(p.entries.len(),1);assert_eq!(p.entries[0].key.seq,1);
    assert!(p.next_request().is_none());
    wait(||reader.join_finished().unwrap().then_some(()));
    let mut next=ReportReader::spawn_exclusive_dashboard(f.0.clone(),"local".into()).unwrap();
    next.close();wait(||next.join_finished().unwrap().then_some(()));
}
