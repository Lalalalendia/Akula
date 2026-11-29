use akula_music_storage::{Store,StoreError,external::{ExternalHistory,Observation,report::{ReportError,
    ranking::{MAX_RANK,RankingRequest,Rankings,read_rankings}
}}};
use rusqlite::{Connection,TransactionBehavior};
use std::{fs,path::PathBuf,sync::atomic::{AtomicU64,Ordering},time::{SystemTime,UNIX_EPOCH}};

static NEXT:AtomicU64=AtomicU64::new(0);
struct Fixture(PathBuf);
impl Fixture {
    fn new()->Self {
        let n=SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos();
        let dir=std::env::temp_dir().join(format!("akula-external-ranking-{}-{n}-{}",std::process::id(),NEXT.fetch_add(1,Ordering::Relaxed)));
        fs::create_dir(&dir).unwrap();
        Self(dir)
    }
    fn path(&self)->PathBuf {self.0.join("external-history.sqlite3")}
    fn open(&self)->ExternalHistory {ExternalHistory::open(&self.path()).unwrap()}
    fn ranks(&self,scope:&str,r:RankingRequest)->Rankings {read_rankings(&self.0,scope,r).unwrap().rankings}
}
impl Drop for Fixture {
    fn drop(&mut self){let _=fs::remove_dir_all(&self.0);}
}
fn request()->RankingRequest {RankingRequest{lo_ms:10,hi_ms:100,limit:10}}
fn receipt(seq:i64,at:i64,ms:i64,title:&str)->Observation<'_> {
    Observation{seq,observed_at_ms:at,estimated_ms:ms,source:"player",title,artist:"artist",album:"album"}
}

#[test]
fn missing_history_is_not_created_and_bounds_are_validated_first() {
    let f=Fixture::new();let r=request();
    let empty=read_rankings(&f.0,"local",r).unwrap();
    assert!(!empty.exists);assert_eq!(empty.request,r);
    assert_eq!(empty.rankings,Rankings::default());
    for bad in [RankingRequest{lo_ms:-1,..r},RankingRequest{hi_ms:10,..r},
        RankingRequest{limit:0,..r},RankingRequest{limit:MAX_RANK+1,..r}] {
        assert!(matches!(read_rankings(&f.0,"local",bad),Err(ReportError::Store(StoreError::InvalidInput))));
    }
    assert!(matches!(read_rankings(&f.0," ",r),Err(ReportError::Store(StoreError::InvalidInput))));
    assert_eq!(fs::read_dir(&f.0).unwrap().count(),0);
}

#[test]
fn ranked_duration_uses_half_open_period_and_scope_not_receipt_count() {
    let f=Fixture::new();let mut db=f.open();
    let a=db.begin("local").unwrap();let b=db.begin("local").unwrap();let other=db.begin("other").unwrap();
    for (seq,at,ms,title) in [(1,9,8000,"before"),(2,10,100,"many"),(3,20,100,"many"),
        (4,30,100,"many"),(5,99,2000,"long"),(6,100,8000,"future")] {
        db.append("local",a,receipt(seq,at,ms,title)).unwrap();
    }
    db.append("local",b,receipt(1,70,1000,"long")).unwrap();
    db.append("other",other,receipt(1,70,8000,"other")).unwrap();
    let ranks=f.ranks("local",request());
    let tracks=&ranks.tracks.entries;
    assert_eq!(tracks.len(),2);
    assert_eq!((tracks[0].title.as_str(),tracks[0].estimated_ms,tracks[0].observations),("long",3000,2));
    assert_eq!((tracks[1].title.as_str(),tracks[1].estimated_ms,tracks[1].observations),("many",300,3));
    assert_eq!(ranks.artists.entries[0].estimated_ms,3300);
    assert_eq!(ranks.albums.entries[0].observations,5);
    assert_eq!(ranks.tracks.entries.iter().map(|x|x.estimated_ms).sum::<i64>(),db.totals("local",10,100).unwrap().estimated_ms);
    assert_eq!(f.ranks("other",request()).tracks.entries[0].title,"other");
    assert_eq!(f.ranks("missing",request()),Rankings::default());
}

#[test]
fn exact_metadata_source_identity_and_missing_names() {
    let f=Fixture::new();let mut db=f.open();let a=db.begin("local").unwrap();
    let rows=[
        receipt(1,10,1000,"one"),
        receipt(2,11,2000,"two"),
        Observation{artist:"different",..receipt(3,12,3000,"one")},
        Observation{source:"other",..receipt(4,13,4000,"one")},
        Observation{artist:" \t\n",album:"",..receipt(5,14,5000,"unknown")},
        Observation{album:"other album",..receipt(6,15,6000,"one")},
    ];
    for r in rows {db.append("local",a,r).unwrap();}
    let ranks=f.ranks("local",request());
    assert_eq!(ranks.tracks.entries.len(),6);
    assert_eq!(ranks.artists.entries.len(),3);
    assert_eq!(ranks.artists.entries[0].artist,"artist");
    assert_eq!(ranks.artists.entries[0].source,"player");
    assert_eq!(ranks.artists.entries[0].estimated_ms,9000);
    assert!(ranks.artists.entries.iter().all(|x|x.title.is_empty()&&x.album.is_empty()&&!x.artist.trim().is_empty()));
    assert_eq!(ranks.albums.entries.len(),4);
    assert!(ranks.albums.entries.iter().all(|x|x.title.is_empty()&&!x.album.is_empty()));
    assert_eq!(ranks.albums.entries[0].album,"other album");
    assert_eq!(ranks.albums.entries[0].estimated_ms,6000);
}

#[test]
fn equal_duration_has_deterministic_order_and_top_limit_is_explicit() {
    let f=Fixture::new();let mut db=f.open();let a=db.begin("local").unwrap();
    for n in 0..55 {
        let name=format!("track-{:02}",54-n);
        db.append("local",a,receipt(n+1,20,1000,&name)).unwrap();
    }
    let r=f.ranks("local",RankingRequest{limit:MAX_RANK,..request()});
    assert_eq!(r.tracks.entries.len(),MAX_RANK);assert!(r.tracks.truncated);
    assert_eq!(r.tracks.entries[0].title,"track-00");
    assert_eq!(r.tracks.entries[49].title,"track-49");
    assert!(!r.artists.truncated);assert!(!r.albums.truncated);
    assert_eq!(r.artists.entries[0].estimated_ms,55000);
    assert_eq!(r.albums.entries[0].observations,55);
}

#[test]
fn uncommitted_wal_rows_never_enter_any_ranking() {
    let f=Fixture::new();let mut db=f.open();let a=db.begin("local").unwrap();
    db.append("local",a,receipt(1,10,1000,"a")).unwrap();
    let mut conn=Connection::open(f.path()).unwrap();
    let tx=conn.transaction_with_behavior(TransactionBehavior::Immediate).unwrap();
    tx.execute("INSERT INTO observation VALUES(?1,2,20,2000,'other','b','other artist','other album')",[a]).unwrap();
    let r=f.ranks("local",request());
    for list in [&r.tracks,&r.artists,&r.albums] {
        assert_eq!(list.entries.len(),1);assert_eq!(list.entries[0].estimated_ms,1000);
    }
    tx.commit().unwrap();
    let r=f.ranks("local",request());
    for list in [&r.tracks,&r.artists,&r.albums] {
        assert_eq!(list.entries.len(),2);assert_eq!(list.entries[0].estimated_ms,2000);
    }
}

#[test]
fn foreign_history_is_refused_without_modifying_it() {
    let f=Fixture::new();drop(Store::open(&f.path()).unwrap());
    assert!(matches!(read_rankings(&f.0,"local",request()),Err(ReportError::Store(StoreError::ForeignDatabase))));
    drop(Store::open(&f.path()).unwrap());
    let invalid=Fixture::new();fs::create_dir(invalid.path()).unwrap();
    assert!(matches!(read_rankings(&invalid.0,"local",request()),Err(ReportError::InvalidFile)));
}

#[path="external_ranking/dashboard.rs"] mod dashboard;
