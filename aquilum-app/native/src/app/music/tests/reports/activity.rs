use super::*;
use akula_music_storage::external::report::history::RowKey;

#[test]
fn activity_switches_periods_and_expands_timeline_without_another_query() {
    let _serial=SERIAL.lock().unwrap_or_else(|e|e.into_inner());
    let dir=tempfile::tempdir().unwrap();
    let mut db=ExternalHistory::open(&dir.path().join("external-history.sqlite3")).unwrap();
    let a=db.begin("local").unwrap();let b=db.begin("local").unwrap();
    let now=Local::now().timestamp_millis()-1000;
    for (id,stamp,source,ms) in [(a,1,"old",1000),(b,now,"player",2000)] {
        db.append("local",id,Observation{seq:1,observed_at_ms:stamp,estimated_ms:ms,
            source,title:"track",artist:"artist",album:"album"}).unwrap();
    }
    let mut c=start(Arc::new(Witness::default()),None).with_history_directory(dir.path().to_path_buf());
    assert!(c.action(Intent::Report(Request::Refresh),Instant::now()));await_report(&mut c);
    assert_eq!(c.model.report.phase,Phase::Ready);
    assert!(c.action(Intent::Show(Section::History),Instant::now()));
    let cached=c.model.report.report.as_ref().unwrap().clone();
    assert_eq!(cached.activity.recent_utc.len(),30);
    assert_eq!(cached.activity.recent_utc.iter().map(|d|d.estimated_ms).sum::<i64>(),2000);
    assert!(has_request(&c,Request::Activity(true)));
    assert!(c.action(Intent::Report(Request::Activity(true)),Instant::now()));
    assert!(c.model.report.activity_open);
    assert!(has_request(&c,Request::Activity(false)));
    assert!(c.action(Intent::Report(Request::Select(Period::AllTime)),Instant::now()));
    let summary=c.model.report.activity().unwrap();
    assert_eq!((summary.sessions,summary.sources,summary.active_utc_days),(2,2,2));
    assert_eq!(summary.first_ms,Some(1));assert_eq!(summary.last_ms,Some(now));
    let extra=db.begin("local").unwrap();
    db.append("local",extra,Observation{seq:1,observed_at_ms:now,estimated_ms:3000,
        source:"player",title:"new",artist:"artist",album:"album"}).unwrap();
    assert_eq!(c.model.report.activity().unwrap().sessions,2);
    assert!(c.action(Intent::Report(Request::Activity(false)),Instant::now()));
    assert!(!c.model.report.activity_open);
    assert!(std::sync::Arc::ptr_eq(&cached,c.model.report.report.as_ref().unwrap()));
    assert!(c.deadline().is_none());
    assert!(c.action(Intent::Report(Request::Refresh),Instant::now()));await_report(&mut c);
    assert_eq!(c.model.report.activity().unwrap().sessions,3);
    assert_eq!(c.model.report.report.as_ref().unwrap().activity.recent_utc.iter().map(|d|d.estimated_ms).sum::<i64>(),5000);
    drop(c);release_reader(dir.path());
}

#[test]
fn deleting_a_receipt_invalidates_activity_and_refresh_removes_its_credit() {
    let _serial=SERIAL.lock().unwrap_or_else(|e|e.into_inner());
    let dir=tempfile::tempdir().unwrap();
    let mut db=ExternalHistory::open(&dir.path().join("external-history.sqlite3")).unwrap();
    let a=db.begin("local").unwrap();
    let now=Local::now().timestamp_millis()-1000;
    db.append("local",a,Observation{seq:1,observed_at_ms:now,estimated_ms:5000,
        source:"player",title:"track",artist:"artist",album:"album"}).unwrap();drop(db);
    let mut c=start(Arc::new(Witness::default()),None).with_history_directory(dir.path().to_path_buf());
    assert!(c.action(Intent::Report(Request::Refresh),Instant::now()));await_report(&mut c);
    assert!(c.action(Intent::Report(Request::Select(Period::AllTime)),Instant::now()));
    assert_eq!(c.model.report.activity().unwrap().sessions,1);
    use super::super::super::browse::{Request as Browse,DeleteState,Phase as BrowsePhase};
    let act=|c:&mut Controller,r|c.action(Intent::Browse(r),Instant::now());
    assert!(act(&mut c,Browse::Open));
    let wait=|c:&mut Controller|{
        let end=Instant::now()+Duration::from_secs(8);
        while c.model.browser.close_blocked()||matches!(c.model.browser.phase,BrowsePhase::Loading|BrowsePhase::Closing){
            assert!(Instant::now()<end,"history activity timeout");
            c.poll(Instant::now());thread::sleep(Duration::from_millis(2));
        }
    };
    wait(&mut c);
    assert!(act(&mut c,Browse::ArmDelete(RowKey{session_id:a,seq:1,observed_at_ms:now})));
    let DeleteState::Confirm{token,..}=c.model.browser.deletion else{panic!("no deletion confirmation")};
    assert!(act(&mut c,Browse::ConfirmDelete(token)));
    assert!(c.model.report.activity().is_none());wait(&mut c);
    assert_eq!(c.model.browser.deletion,DeleteState::Done(true));
    assert!(act(&mut c,Browse::Back));wait(&mut c);
    assert!(c.action(Intent::Report(Request::Refresh),Instant::now()));await_report(&mut c);
    assert_eq!(c.model.report.activity().unwrap().sessions,0);
    assert!(c.model.report.report.as_ref().unwrap().activity.recent_utc.iter().all(|d|d.estimated_ms==0));
    drop(c);release_reader(dir.path());
}
