use super::*;
use super::super::model::Section;
use super::super::reports::{Category,Period,Phase,Request,calendar::{bounds_at,first_valid}};
use akula_music_storage::{Store,external::{ExternalHistory,Observation,report::worker::{ReportReader,ReaderError}}};
use chrono::{FixedOffset,Local,NaiveDate,TimeDelta,TimeZone};
use std::sync::Mutex;

// The production reader has process-wide admission; serialize these UI
// witnesses, including the detached worker's actual teardown.
static SERIAL:Mutex<()>=Mutex::new(());
fn await_report(c:&mut Controller) {
    let end=Instant::now()+Duration::from_secs(8);
    while c.model.report.phase==Phase::Loading {
        assert!(Instant::now()<end,"history report timeout");
        c.poll(Instant::now());
        thread::sleep(Duration::from_millis(2));
    }
}
fn release_reader(dir:&std::path::Path) {
    let end=Instant::now()+Duration::from_secs(8);
    let mut r=loop {
        match ReportReader::spawn_exclusive(dir.to_path_buf(),"local".into()) {
            Ok(r)=>break r,
            Err(ReaderError::Busy)=>{},
            Err(e)=>panic!("reader lease: {e:?}"),
        }
        assert!(Instant::now()<end,"reader lease timeout");
        thread::sleep(Duration::from_millis(2));
    };
    r.close();
    while !r.join_finished().unwrap() {
        assert!(Instant::now()<end,"reader teardown timeout");
        thread::sleep(Duration::from_millis(2));
    }
}
fn has_request(c:&Controller,request:Request)->bool {
    let (_,ids)=layout::card(&c.model);
    ids.actions.iter().any(|(_,a)|matches!(a,Action::Worker(Intent::Report(r)) if *r==request))
}

#[test]
fn report_calendar_uses_local_midnight_monday_and_independent_month_start() {
    let zone=FixedOffset::east_opt(5*3600).unwrap();
    let now=zone.with_ymd_and_hms(2026,11,1,0,0,0).single().unwrap();
    let b=bounds_at(now).unwrap();
    assert_eq!(b.day_start_ms,now.timestamp_millis());
    assert_eq!(b.month_start_ms,b.day_start_ms);
    assert_eq!(b.week_start_ms,zone.with_ymd_and_hms(2026,10,26,0,0,0).single().unwrap().timestamp_millis());
    assert_eq!(b.end_ms,b.day_start_ms+1);
    let west=FixedOffset::west_opt(7*3600).unwrap();
    let now=west.with_ymd_and_hms(2024,2,29,23,59,59).single().unwrap();
    let b=bounds_at(now).unwrap();
    assert_eq!(b.day_start_ms,west.with_ymd_and_hms(2024,2,29,0,0,0).single().unwrap().timestamp_millis());
    assert_eq!(b.week_start_ms,west.with_ymd_and_hms(2024,2,26,0,0,0).single().unwrap().timestamp_millis());
    assert_eq!(b.month_start_ms,west.with_ymd_and_hms(2024,2,1,0,0,0).single().unwrap().timestamp_millis());
}

#[test]
fn report_calendar_resolves_midnight_gap_and_skipped_date_without_guessing_an_offset() {
    let date=NaiveDate::from_ymd_opt(2026,3,29).unwrap();
    let midnight=date.and_hms_opt(0,0,0).unwrap();
    let first=midnight+TimeDelta::seconds(3615);
    assert_eq!(first_valid(date,|t|(t>=first).then(||t.and_utc().timestamp_millis())),
        Some(first.and_utc().timestamp_millis()));
    let first=midnight+TimeDelta::days(1);
    assert_eq!(first_valid(date,|t|(t>=first).then(||t.and_utc().timestamp_millis())),
        Some(first.and_utc().timestamp_millis()));
    assert_eq!(first_valid(date,|_|None),None);
}

#[test]
fn report_reads_only_committed_history_without_player_selection_and_switches_cached_periods() {
    let _serial=SERIAL.lock().unwrap_or_else(|e|e.into_inner());
    let dir=tempfile::tempdir().unwrap();
    let path=dir.path().join("external-history.sqlite3");
    let w=Arc::new(Witness::default());
    let mut c=start(w.clone(),None).with_history_directory(dir.path().to_path_buf());
    assert!(c.model.selected.is_none());
    assert!(!has_request(&c,Request::Refresh));
    let (_,ids)=layout::card(&c.model);
    assert!(ids.actions.iter().any(|(_,a)|matches!(a,Action::Worker(Intent::List))));
    assert!(c.action(Intent::Show(Section::History),Instant::now()));
    assert!(has_request(&c,Request::Refresh));
    assert!(c.action(Intent::Report(Request::Refresh),Instant::now()));
    assert!(!c.action(Intent::Report(Request::Refresh),Instant::now()));
    await_report(&mut c);
    assert_eq!(c.model.report.phase,Phase::Ready);
    assert!(!c.model.report.report.as_ref().unwrap().report.exists);
    assert!(!path.exists());
    assert!(c.deadline().is_none());

    let mut db=ExternalHistory::open(&path).unwrap();
    let id=db.begin("local").unwrap();
    let now=Local::now().timestamp_millis();
    for (seq,stamp,ms,title) in [(1,1,1000,"old"),(2,now,2000,"current"),
        (3,i64::MAX-1,3000,"future")] {
        db.append("local",id,Observation{seq,observed_at_ms:stamp,estimated_ms:ms,
            source:"player",title,artist:"artist",album:"album"}).unwrap();
    }
    assert!(c.action(Intent::Report(Request::Refresh),Instant::now()));
    await_report(&mut c);
    assert_eq!(c.model.report.phase,Phase::Ready);
    assert!(c.model.report.as_of().is_some());
    for period in Period::ALL {assert!(has_request(&c,Request::Select(period)));}
    assert!(c.action(Intent::Report(Request::Select(Period::AllTime)),Instant::now()));
    let total=c.model.report.totals().unwrap();
    assert_eq!(total.estimated_ms,3000);assert_eq!(total.distinct_labels,2);
    assert_eq!(total.observations,2);
    assert!(c.deadline().is_none());assert!(!c.model.observing);
    assert_eq!(w.statuses.load(Ordering::Acquire),0);
    assert_eq!(w.controls.load(Ordering::Acquire),0);
    assert!(c.action(Intent::Show(Section::Player),Instant::now()));
    let selected=approve(&mut c,0);
    let (_,ids)=layout::card(&c.model);
    assert!(!has_request(&c,Request::Refresh));
    let status=ids.actions.iter().position(|(_,a)|matches!(a,Action::Worker(Intent::Status(t)) if *t==selected)).unwrap();
    let observation=ids.actions.iter().position(|(_,a)|matches!(a,Action::Worker(Intent::Observe(t,true)) if *t==selected)).unwrap();
    let play=ids.actions.iter().position(|(_,a)|matches!(a,Action::Worker(Intent::Control(t,Control::Play)) if *t==selected)).unwrap();
    assert!(play<status && status<observation,"transport controls precede status and observation");
    assert!(c.action(Intent::Show(Section::History),Instant::now()));
    assert!(has_request(&c,Request::Refresh));
    assert!(controls_in_card(&c).is_empty());
    assert_eq!(w.controls.load(Ordering::Acquire),0);
    assert!(!c.model.observing);
    drop(c);release_reader(dir.path());
}

#[test]
fn report_failure_is_distinct_from_absent_history_and_explicit_refresh_recovers() {
    let _serial=SERIAL.lock().unwrap_or_else(|e|e.into_inner());
    let dir=tempfile::tempdir().unwrap();
    let path=dir.path().join("external-history.sqlite3");
    drop(Store::open(&path).unwrap());
    let mut c=start(Arc::new(Witness::default()),None).with_history_directory(dir.path().to_path_buf());
    assert!(c.action(Intent::Report(Request::Refresh),Instant::now()));
    await_report(&mut c);
    assert_eq!(c.model.report.phase,Phase::Failed);
    assert!(c.model.report.report.is_none());
    assert!(c.deadline().is_none());
    drop(Store::open(&path).unwrap());
    std::fs::remove_file(&path).unwrap();
    assert!(c.action(Intent::Report(Request::Refresh),Instant::now()));
    await_report(&mut c);
    assert_eq!(c.model.report.phase,Phase::Ready);
    assert!(!c.model.report.report.as_ref().unwrap().report.exists);
    assert!(!path.exists());
    drop(c);release_reader(dir.path());
}

#[test]
fn ranking_switches_use_one_cached_snapshot_and_refresh_only_on_request() {
    let _serial=SERIAL.lock().unwrap_or_else(|e|e.into_inner());
    let dir=tempfile::tempdir().unwrap();
    let path=dir.path().join("external-history.sqlite3");
    let w=Arc::new(Witness::default());
    let mut c=start(w.clone(),None).with_history_directory(dir.path().to_path_buf());
    assert!(c.action(Intent::Show(Section::History),Instant::now()));
    let mut db=ExternalHistory::open(&path).unwrap();
    let id=db.begin("local").unwrap();
    let stamp=Local::now().timestamp_millis()-1000;
    for (seq,ms,title) in [(1,1000,"short"),(2,5000,"long")] {
        db.append("local",id,Observation{seq,observed_at_ms:stamp,estimated_ms:ms,
            source:"player",title,artist:"artist",album:"album"}).unwrap();
    }
    assert!(c.action(Intent::Report(Request::Refresh),Instant::now()));
    await_report(&mut c);
    assert_eq!(c.model.report.phase,Phase::Ready);
    let first=c.model.report.report.as_ref().unwrap().clone();
    assert!(c.action(Intent::Report(Request::Select(Period::AllTime)),Instant::now()));
    for category in Category::ALL {assert!(has_request(&c,Request::Rank(category)));}
    assert_eq!(c.model.report.ranking().unwrap().entries[0].title,"long");
    let id=db.begin("local").unwrap();
    db.append("local",id,Observation{seq:1,observed_at_ms:stamp,estimated_ms:8000,
        source:"player",title:"new",artist:"other",album:"other album"}).unwrap();
    assert!(c.action(Intent::Report(Request::Rank(Category::Artists)),Instant::now()));
    assert_eq!(c.model.report.ranking().unwrap().entries[0].estimated_ms,6000);
    assert!(c.action(Intent::Report(Request::Rank(Category::Albums)),Instant::now()));
    assert_eq!(c.model.report.ranking().unwrap().entries[0].album,"album");
    assert_eq!(c.model.report.totals().unwrap().estimated_ms,6000);
    assert!(std::sync::Arc::ptr_eq(&first,c.model.report.report.as_ref().unwrap()));
    assert!(c.deadline().is_none());
    assert!(c.action(Intent::Report(Request::Refresh),Instant::now()));
    await_report(&mut c);
    assert_eq!(c.model.report.totals().unwrap().estimated_ms,14000);
    assert_eq!(c.model.report.ranking().unwrap().entries[0].album,"other album");
    assert!(!std::sync::Arc::ptr_eq(&first,c.model.report.report.as_ref().unwrap()));
    assert!(!c.model.observing);
    assert_eq!(w.statuses.load(Ordering::Acquire),0);
    assert_eq!(w.controls.load(Ordering::Acquire),0);
    drop(c);release_reader(dir.path());
}

#[path="reports/maintenance.rs"] mod maintenance;

#[path="reports/browse.rs"] mod browse;

#[path="reports/activity.rs"] mod activity;
