use akula_music_storage::{StoreError,external::{ExternalHistory,Observation,report::{Bounds,ReportError,dashboard::{read_dashboard,activity::{DAY_MS,RECENT_DAYS,PeriodActivity}}},writer::maintenance::delete_observation,report::history::RowKey}};
use rusqlite::Connection;
use std::{fs,path::PathBuf,sync::atomic::{AtomicU64,Ordering},time::{SystemTime,UNIX_EPOCH}};
static NEXT:AtomicU64=AtomicU64::new(0);
struct Fixture(PathBuf);
impl Fixture {
    fn new()->Self {
        let n=SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos();
        let dir=std::env::temp_dir().join(format!("akula-activity-{}-{n}-{}",std::process::id(),NEXT.fetch_add(1,Ordering::Relaxed)));
        fs::create_dir(&dir).unwrap();Self(dir)
    }
    fn path(&self)->PathBuf {self.0.join("external-history.sqlite3")}
    fn open(&self)->ExternalHistory {ExternalHistory::open(&self.path()).unwrap()}
}
impl Drop for Fixture {fn drop(&mut self){let _=fs::remove_dir_all(&self.0);}}
fn bounds()->Bounds {Bounds{day_start_ms:40*DAY_MS+2,week_start_ms:35*DAY_MS,month_start_ms:37*DAY_MS,end_ms:40*DAY_MS+1000}}
fn receipt(seq:i64,stamp:i64,source:&str,ms:i64)->Observation<'_> {
    Observation{seq,observed_at_ms:stamp,estimated_ms:ms,source,title:"track",artist:"artist",album:"album"}
}

#[test]
fn timeline_keeps_empty_dates_and_exact_exclusive_boundaries() {
    let f=Fixture::new();let mut db=f.open();
    let a=db.begin("local").unwrap();let b=db.begin("local").unwrap();let foreign=db.begin("other").unwrap();
    let bound=bounds();
    for (seq,stamp,ms) in [(1,10*DAY_MS+DAY_MS-1,1000),(2,11*DAY_MS,2000),
        (3,35*DAY_MS,3000),(4,40*DAY_MS+1,4000),(5,40*DAY_MS+2,5000),
        (6,bound.end_ms-1,6000),(7,bound.end_ms,7000)]{
        db.append("local",a,receipt(seq,stamp,"Player",ms)).unwrap();
    }
    db.append("local",b,receipt(1,40*DAY_MS+3,"player",8000)).unwrap();
    db.append("other",foreign,receipt(1,40*DAY_MS+3,"other",8000)).unwrap();
    let d=read_dashboard(&f.0,"local",bound).unwrap();
    let days=&d.activity.recent_utc;
    assert_eq!(days.len(),RECENT_DAYS);assert_eq!(days[0].utc_start_ms,11*DAY_MS);
    assert_eq!(days.last().unwrap().utc_start_ms,40*DAY_MS);
    assert!(days.windows(2).all(|p|p[1].utc_start_ms-p[0].utc_start_ms==DAY_MS));
    assert_eq!(days[0].estimated_ms,2000);
    assert_eq!(days[1].estimated_ms,0);assert_eq!(days[1].observations,0);
    assert_eq!(days[24].estimated_ms,3000);
    assert_eq!(days[29].estimated_ms,23000);assert_eq!(days[29].observations,4);
    assert_eq!(days.iter().map(|x|x.estimated_ms).sum::<i64>(),28000);
    assert_eq!(d.report.totals.all_time.estimated_ms,29000);
    let p=d.activity.periods;
    assert_eq!((p[0].sessions,p[0].sources,p[0].active_utc_days),(2,2,1));
    assert_eq!(p[0].first_ms,Some(40*DAY_MS+2));assert_eq!(p[0].last_ms,Some(bound.end_ms-1));
    assert_eq!(p[1].active_utc_days,2);assert_eq!(p[2].active_utc_days,1);assert_eq!(p[3].active_utc_days,4);
}

#[test]
fn exact_midnight_cutoff_has_no_unobserved_future_bucket_and_epoch_is_safe() {
    let f=Fixture::new();let b=Bounds{day_start_ms:0,week_start_ms:0,month_start_ms:0,end_ms:1};
    let d=read_dashboard(&f.0,"local",b).unwrap();
    assert!(!d.report.exists);assert_eq!(d.activity.recent_utc.len(),1);assert_eq!(d.activity.recent_utc[0].utc_start_ms,0);
    assert!(d.activity.periods.iter().all(|p|*p==PeriodActivity::default()));
    let b=Bounds{day_start_ms:39*DAY_MS,week_start_ms:35*DAY_MS,month_start_ms:37*DAY_MS,end_ms:40*DAY_MS};
    let d=read_dashboard(&f.0,"local",b).unwrap();assert_eq!(d.activity.recent_utc.last().unwrap().utc_start_ms,39*DAY_MS);
    assert_eq!(fs::read_dir(&f.0).unwrap().count(),0);
    assert!(matches!(read_dashboard(&f.0,"local",Bounds{end_ms:0,..b}),Err(ReportError::Store(StoreError::InvalidInput))));
}

#[test]
fn activity_matches_committed_snapshot_and_deletion_refresh() {
    let f=Fixture::new();let mut db=f.open();let a=db.begin("local").unwrap();
    let b=bounds();let stamp=b.end_ms-2;
    db.append("local",a,receipt(1,stamp,"player",1000)).unwrap();
    let mut conn=Connection::open(f.path()).unwrap();
    let tx=conn.transaction().unwrap();
    tx.execute("INSERT INTO observation VALUES(?1,2,?2,2000,'other','b','artist','album')",rusqlite::params![a,stamp]).unwrap();
    let before=read_dashboard(&f.0,"local",b).unwrap();
    assert_eq!(before.activity.recent_utc.last().unwrap().estimated_ms,1000);
    assert_eq!(before.activity.periods[3].sources,1);
    assert_eq!(before.report.totals.all_time.estimated_ms,1000);
    tx.commit().unwrap();
    let after=read_dashboard(&f.0,"local",b).unwrap();
    assert_eq!(after.activity.recent_utc.last().unwrap().estimated_ms,3000);
    assert_eq!(after.activity.periods[3].sources,2);
    assert_eq!(after.report.totals.all_time.estimated_ms,3000);
    drop(conn);drop(db);
    assert!(delete_observation(&f.0,"local",RowKey{session_id:a,seq:2,observed_at_ms:stamp}).unwrap());
    assert_eq!(read_dashboard(&f.0,"local",b).unwrap().activity,before.activity);
}
