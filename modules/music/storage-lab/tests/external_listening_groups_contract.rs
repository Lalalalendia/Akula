use akula_music_storage::{Store,StoreError,external::{ExternalHistory,Observation,report::{ReportError,
    history::{Field,Filter,MAX_PAGE,groups::{GroupRequest,GroupPage,read_groups}}}}};
use std::{fs,path::PathBuf,sync::atomic::{AtomicU64,Ordering},time::{SystemTime,UNIX_EPOCH}};
static NEXT:AtomicU64=AtomicU64::new(0);
struct Fixture(PathBuf);
impl Fixture {
    fn new()->Self {
        let n=SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos();
        let dir=std::env::temp_dir().join(format!("akula-listening-groups-{}-{n}-{}",std::process::id(),NEXT.fetch_add(1,Ordering::Relaxed)));
        fs::create_dir(&dir).unwrap();Self(dir)
    }
    fn path(&self)->PathBuf {self.0.join("external-history.sqlite3")}
    fn open(&self)->ExternalHistory {ExternalHistory::open(&self.path()).unwrap()}
    fn page(&self,request:GroupRequest)->GroupPage {read_groups(&self.0,"local",request).unwrap()}
}
impl Drop for Fixture {fn drop(&mut self){let _=fs::remove_dir_all(&self.0);}}
fn filter()->Filter {Filter{lo_ms:0,hi_ms:1_000_000_000,source:None,field:Field::Any,search:String::new()}}
fn first(limit:usize)->GroupRequest {GroupRequest::first(filter(),limit).unwrap()}
fn receipt(seq:i64,at:i64,title:&str)->Observation<'_> {
    Observation{seq,observed_at_ms:at,estimated_ms:4900,source:"player",title,artist:"artist",album:"album"}
}

#[test]
fn groups_keep_only_credited_progress_and_split_on_gap_track_or_metadata_change() {
    let f=Fixture::new();let mut db=f.open();let a=db.begin("local").unwrap();
    for r in [receipt(1,1000,"a"),receipt(2,6000,"a"),
        Observation{estimated_ms:1000,..receipt(3,11000,"a")},
        receipt(4,20000,"a"),receipt(5,25000,"b"),
        Observation{artist:"different",..receipt(6,30000,"b")},
        Observation{artist:"different",..receipt(7,30000,"b")},
        Observation{artist:"different",source:"other",..receipt(8,35000,"b")}
    ] {db.append("local",a,r).unwrap();}
    let p=f.page(first(100));
    assert_eq!(p.entries.len(),6);
    let g=p.entries.last().unwrap();
    assert_eq!((g.first.seq,g.last.seq,g.observations,g.estimated_ms),(1,3,3,10800));
    assert_eq!(g.last.observed_at_ms-g.first.observed_at_ms,10000);
    assert_eq!(p.entries.iter().map(|g|g.estimated_ms).sum::<i64>(),35300);
    assert!(p.next_request().is_none());
}

#[test]
fn interleaved_sessions_are_independent_and_scope_isolated() {
    let f=Fixture::new();let mut db=f.open();
    let a=db.begin("local").unwrap();let b=db.begin("local").unwrap();let foreign=db.begin("other").unwrap();
    for seq in 1..=3 {
        db.append("local",a,receipt(seq,seq*5000,"same")).unwrap();
        db.append("local",b,receipt(seq,seq*5000+1000,"same")).unwrap();
        db.append("other",foreign,receipt(seq,seq*5000+2000,"same")).unwrap();
    }
    let p=f.page(first(10));
    assert_eq!(p.entries.len(),2);
    assert_eq!((p.entries[0].last.session_id,p.entries[1].last.session_id),(b,a));
    assert!(p.entries.iter().all(|g|g.observations==3 && g.estimated_ms==14700));
}

#[test]
fn applied_filter_never_bridges_excluded_receipts_or_period_boundaries() {
    let f=Fixture::new();let mut db=f.open();let a=db.begin("local").unwrap();
    for (seq,title) in [(1,"match"),(2,"match"),(3,"other"),(4,"match"),(5,"match"),(6,"match")] {
        db.append("local",a,Observation{estimated_ms:1000,..receipt(seq,seq*1000,title)}).unwrap();
    }
    let request=GroupRequest::first(Filter{lo_ms:2000,hi_ms:6000,field:Field::Track,search:"MATCH".into(),..filter()},10).unwrap();
    let p=f.page(request);
    assert_eq!(p.entries.len(),2);
    assert_eq!((p.entries[0].first.seq,p.entries[0].last.seq,p.entries[0].estimated_ms),(4,5,2000));
    assert_eq!((p.entries[1].first.seq,p.entries[1].last.seq,p.entries[1].estimated_ms),(2,2,1000));
}

#[test]
fn pagination_keeps_whole_long_groups_and_orders_equal_end_times() {
    let f=Fixture::new();let mut db=f.open();
    let a=db.begin("local").unwrap();let b=db.begin("local").unwrap();
    for seq in 1..=235 {db.append("local",a,receipt(seq,seq*5000,"long")).unwrap();}
    for seq in 1..=107 {
        db.append("local",b,receipt(seq,1_175_000,if seq%2==0{"even"}else{"odd"})).unwrap();
    }
    let mut next=Some(first(7));let mut keys=Vec::new();let mut count=0;let mut total=0;
    while let Some(request)=next {
        assert_eq!(request.filter(),&filter());assert_eq!(request.limit(),7);
        let page=f.page(request);assert!(page.entries.len()<=7);
        for group in &page.entries {
            if group.title=="long" {assert_eq!(group.observations,235);assert_eq!((group.first.seq,group.last.seq),(1,235));}
            keys.push(group.last);count+=group.observations;total+=group.estimated_ms;
        }
        next=page.next_request();
        assert!(keys.len()<=108);
    }
    assert_eq!(keys.len(),108);assert!(keys.windows(2).all(|p|p[0]>p[1]));
    assert_eq!(count,342);assert_eq!(total,342*4900);
}

#[test]
fn missing_history_and_invalid_requests_do_not_create_database() {
    let f=Fixture::new();let p=f.page(first(10));
    assert!(!p.exists);assert!(p.entries.is_empty());assert!(p.next_request().is_none());
    assert!(GroupRequest::first(filter(),0).is_err());
    assert!(GroupRequest::first(filter(),MAX_PAGE+1).is_err());
    assert!(GroupRequest::first(Filter{lo_ms:-1,..filter()},1).is_err());
    assert!(read_groups(&f.0," ",first(10)).is_err());
    assert_eq!(fs::read_dir(&f.0).unwrap().count(),0);
    drop(Store::open(&f.path()).unwrap());
    assert!(matches!(read_groups(&f.0,"local",first(10)),Err(ReportError::Store(StoreError::ForeignDatabase))));
}

#[test]
fn corrupt_metadata_cannot_be_hidden_inside_a_group() {
    let f=Fixture::new();let mut db=f.open();let a=db.begin("local").unwrap();
    db.append("local",a,receipt(1,5000,"valid")).unwrap();drop(db);
    let conn=rusqlite::Connection::open(f.path()).unwrap();
    conn.execute("INSERT INTO observation VALUES(?1,2,10000,1000,'player',?2,'artist','album')",
        rusqlite::params![a,"x".repeat(2049)]).unwrap();drop(conn);
    assert!(matches!(read_groups(&f.0,"local",first(10)),Err(ReportError::Store(StoreError::Sql(_)))));
}
