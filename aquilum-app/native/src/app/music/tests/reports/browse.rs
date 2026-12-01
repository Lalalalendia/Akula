use super::*;
use super::super::super::{browse::{Request as Browse,Phase as BrowsePhase},maintenance::Request as Clear};
use akula_music_storage::external::report::history::{Field,MAX_SEARCH_BYTES};

fn act(c:&mut Controller,r:Browse)->bool {c.action(Intent::Browse(r),Instant::now())}
fn visible(c:&Controller,r:Browse)->bool {
    let (_,ids)=layout::card(&c.model);
    ids.actions.iter().any(|(_,a)|matches!(a,Action::Worker(Intent::Browse(k)) if *k==r))
}
fn settle(c:&mut Controller) {
    let end=Instant::now()+Duration::from_secs(8);
    while matches!(c.model.browser.phase,BrowsePhase::Loading|BrowsePhase::Closing) {
        assert!(Instant::now()<end,"history browse timeout");
        c.poll(Instant::now());thread::sleep(Duration::from_millis(2));
    }
}
fn page(c:&Controller)->&akula_music_storage::external::report::history::HistoryPage {
    assert_eq!(c.model.browser.phase,BrowsePhase::Ready);
    c.model.browser.page.as_deref().unwrap()
}
fn row(seq:i64,stamp:i64,title:&str)->Observation<'_> {
    Observation{seq,observed_at_ms:stamp,estimated_ms:4900,source:"player",title,artist:"artist",album:"album"}
}

#[test]
fn browsing_hands_off_dashboard_lease_and_pages_forward_back_without_media_access() {
    let _serial=SERIAL.lock().unwrap_or_else(|e|e.into_inner());
    let dir=tempfile::tempdir().unwrap();
    let mut db=ExternalHistory::open(&dir.path().join("external-history.sqlite3")).unwrap();
    let id=db.begin("local").unwrap();
    for seq in 1..=53 {db.append("local",id,row(seq,seq*1000,"track")).unwrap();}
    drop(db);
    let w=Arc::new(Witness::default());
    let mut c=start(w.clone(),None).with_history_directory(dir.path().to_path_buf());
    assert!(c.action(Intent::Report(Request::Refresh),Instant::now()));await_report(&mut c);
    assert_eq!(c.model.report.report.as_ref().unwrap().report.totals.all_time.observations,53);
    assert!(c.action(Intent::Show(Section::History),Instant::now()));
    assert!(visible(&c,Browse::Open));assert!(act(&mut c,Browse::Open));
    assert!(!c.action(Intent::Show(Section::Catalog),Instant::now()));
    assert!(!layout::card(&c.model).1.actions.iter().any(|(_,a)|matches!(a,Action::Worker(Intent::Show(_)))));
    assert!(!act(&mut c,Browse::Open));assert!(!c.action(Intent::List,Instant::now()));
    settle(&mut c);assert_eq!(page(&c).entries.len(),25);
    assert_eq!(page(&c).entries[0].key.seq,53);assert!(visible(&c,Browse::Next));
    assert!(!visible(&c,Browse::Previous));assert!(layout::card(&c.model).1.search.is_some());
    assert!(act(&mut c,Browse::Next));settle(&mut c);
    assert_eq!(page(&c).entries[0].key.seq,28);
    assert!(visible(&c,Browse::Previous));
    assert!(act(&mut c,Browse::Next));settle(&mut c);
    assert_eq!(page(&c).entries.len(),3);assert!(!visible(&c,Browse::Next));
    assert!(act(&mut c,Browse::Previous));settle(&mut c);
    assert_eq!(page(&c).entries[0].key.seq,28);
    assert!(act(&mut c,Browse::Search));settle(&mut c);
    assert_eq!(page(&c).entries[0].key.seq,53);
    assert!(!c.action(Intent::Report(Request::Refresh),Instant::now()));
    assert!(!c.action(Intent::Maintenance(Clear::Arm),Instant::now()));
    assert!(act(&mut c,Browse::Back));settle(&mut c);
    assert_eq!(c.model.browser.phase,BrowsePhase::Closed);
    assert!(c.deadline().is_none());assert!(c.model.browser.page.is_none());
    assert!(c.action(Intent::Report(Request::Refresh),Instant::now()));await_report(&mut c);
    assert_eq!(c.model.report.report.as_ref().unwrap().report.totals.all_time.observations,53);
    assert_eq!(w.statuses.load(Ordering::Acquire),0);
    assert_eq!(w.controls.load(Ordering::Acquire),0);
    drop(c);release_reader(dir.path());
}

#[test]
fn explicit_search_applies_field_and_period_and_rejects_oversized_input() {
    let _serial=SERIAL.lock().unwrap_or_else(|e|e.into_inner());
    let dir=tempfile::tempdir().unwrap();
    let mut db=ExternalHistory::open(&dir.path().join("external-history.sqlite3")).unwrap();
    let id=db.begin("local").unwrap();let now=Local::now();
    db.append("local",id,row(1,1,"Alpha old")).unwrap();
    db.append("local",id,Observation{artist:"Alpha",..row(2,now.timestamp_millis(),"other")}).unwrap();
    db.append("local",id,row(3,now.timestamp_millis(),"ALPHA new")).unwrap();drop(db);
    let mut c=start(Arc::new(Witness::default()),None).with_history_directory(dir.path().to_path_buf());
    assert!(act(&mut c,Browse::Open));settle(&mut c);assert_eq!(page(&c).entries.len(),3);
    assert!(c.edit_history_search("alpha"));assert!(c.model.browser.dirty);
    assert!(c.deadline().is_none());assert!(!act(&mut c,Browse::Next));
    assert!(act(&mut c,Browse::Field(Field::Track)));
    assert!(act(&mut c,Browse::Search));settle(&mut c);assert_eq!(page(&c).entries.len(),2);
    assert!(act(&mut c,Browse::Field(Field::Artist)));
    assert!(act(&mut c,Browse::Search));settle(&mut c);
    assert_eq!(page(&c).entries[0].title,"other");assert_eq!(page(&c).entries.len(),1);
    assert!(act(&mut c,Browse::Field(Field::Track)));
    assert!(act(&mut c,Browse::Period(Period::Month)));assert!(act(&mut c,Browse::Search));settle(&mut c);
    assert!(page(&c).entries.iter().all(|r|r.key.observed_at_ms>1));
    assert!(c.edit_history_search(&"я".repeat(MAX_SEARCH_BYTES)));
    assert!(c.model.browser.invalid);assert!(c.model.browser.draft.len()<=MAX_SEARCH_BYTES);
    assert!(act(&mut c,Browse::Search));assert_eq!(c.model.browser.phase,BrowsePhase::Failed);
    assert!(c.model.browser.page.is_none());assert!(c.deadline().is_none());
    assert!(c.edit_history_search(""));assert!(act(&mut c,Browse::Period(Period::AllTime)));
    assert!(act(&mut c,Browse::Search));settle(&mut c);assert_eq!(page(&c).entries.len(),3);
    assert!(act(&mut c,Browse::Back));settle(&mut c);
    assert!(!c.edit_history_search("stale event"));
    drop(c);release_reader(dir.path());
}

#[test]
fn absent_history_is_read_only_and_foreign_history_is_an_error() {
    let _serial=SERIAL.lock().unwrap_or_else(|e|e.into_inner());
    let dir=tempfile::tempdir().unwrap();let path=dir.path().join("external-history.sqlite3");
    let mut c=start(Arc::new(Witness::default()),None).with_history_directory(dir.path().to_path_buf());
    assert!(act(&mut c,Browse::Open));settle(&mut c);
    assert!(!page(&c).exists);assert!(page(&c).entries.is_empty());assert!(!path.exists());
    assert!(act(&mut c,Browse::Back));settle(&mut c);
    drop(Store::open(&path).unwrap());
    assert!(act(&mut c,Browse::Open));settle(&mut c);
    assert_eq!(c.model.browser.phase,BrowsePhase::Failed);assert!(c.model.browser.page.is_none());
    assert!(act(&mut c,Browse::Back));settle(&mut c);
    drop(c);release_reader(dir.path());drop(Store::open(&path).unwrap());
}

#[test]
fn history_browsing_is_refused_during_observation_and_clear_confirmation() {
    let _serial=SERIAL.lock().unwrap_or_else(|e|e.into_inner());
    let dir=tempfile::tempdir().unwrap();
    let mut c=start(Arc::new(Witness::default()),None).with_history_directory(dir.path().to_path_buf());
    let token=approve(&mut c,0);
    assert!(c.action(Intent::Observe(token,true),Instant::now()));drain_request(&mut c);
    assert!(c.action(Intent::Show(Section::History),Instant::now()));
    assert!(!act(&mut c,Browse::Open));assert!(!visible(&c,Browse::Open));
    assert!(c.action(Intent::Observe(token,false),Instant::now()));
    assert!(c.action(Intent::Maintenance(Clear::Arm),Instant::now()));
    assert!(!act(&mut c,Browse::Open));
    let super::super::super::maintenance::View::Confirm(id)=c.model.maintenance else{panic!("no clear token");};
    assert!(c.action(Intent::Maintenance(Clear::Cancel(id)),Instant::now()));
    assert!(act(&mut c,Browse::Open));settle(&mut c);
    assert!(!c.action(Intent::Persist(token),Instant::now()));
    assert!(!c.action(Intent::Observe(token,true),Instant::now()));
    assert!(act(&mut c,Browse::Back));settle(&mut c);
    assert!(!c.model.observing);assert!(!dir.path().join("external-history.sqlite3").exists());
    drop(c);release_reader(dir.path());
}


#[test]
fn export_uses_applied_filter_not_current_page_and_refuses_duplicate_job() {
    use super::super::super::browse::ExportState;
    use akula_music_storage::external::report::history::export::Format;
    let _serial=SERIAL.lock().unwrap_or_else(|e|e.into_inner());
    let dir=tempfile::tempdir().unwrap();
    let mut db=ExternalHistory::open(&dir.path().join("external-history.sqlite3")).unwrap();
    let id=db.begin("local").unwrap();
    for seq in 1..=53 {db.append("local",id,row(seq,seq*1000,"track")).unwrap();}
    db.append("local",id,row(54,54000,"other")).unwrap();drop(db);
    let mut c=start(Arc::new(Witness::default()),None).with_history_directory(dir.path().to_path_buf());
    assert!(act(&mut c,Browse::Open));settle(&mut c);
    assert!(c.edit_history_search("track"));
    let destination=dir.path().join("history.json");
    assert!(!c.export_history(Format::Json,destination.clone(),Instant::now()));
    assert!(act(&mut c,Browse::Search));settle(&mut c);
    assert!(act(&mut c,Browse::Next));settle(&mut c);
    assert_eq!(page(&c).entries.len(),25);
    assert!(c.export_history(Format::Json,destination.clone(),Instant::now()));
    assert!(!c.export_history(Format::Json,dir.path().join("duplicate.json"),Instant::now()));
    assert!(!act(&mut c,Browse::Back));
    assert!(!c.edit_history_search("other"));
    let end=Instant::now()+Duration::from_secs(8);
    while c.model.browser.export.busy() {
        assert!(Instant::now()<end,"history export timeout");
        c.poll(Instant::now());thread::sleep(Duration::from_millis(2));
    }
    assert_eq!(c.model.browser.export,ExportState::Done(53));
    let json:serde_json::Value=serde_json::from_slice(&std::fs::read(destination).unwrap()).unwrap();
    let rows=json["observations"].as_array().unwrap();
    assert_eq!(rows.len(),53);assert!(rows.iter().all(|r|r["title"]=="track"));
    assert_eq!(page(&c).entries[0].key.seq,28);
    assert!(act(&mut c,Browse::Back));settle(&mut c);
    drop(c);release_reader(dir.path());
}

use super::super::super::browse::export::{Cancel,save};
use akula_music_storage::external::report::history::{Filter,export::Format};
fn filter()->Filter {Filter{lo_ms:0,hi_ms:1000,source:None,field:Field::Any,search:String::new()}}
#[test]
fn pre_cancellation_and_collision_never_replace_destination() {
    let dir=tempfile::tempdir().unwrap();
    let path=dir.path().join("export.json");
    std::fs::write(&path,"keep").unwrap();
    let cancel=Cancel::default();
    assert!(save(dir.path(),"local",filter(),Format::Json,&path,&cancel).is_err());
    assert_eq!(std::fs::read_to_string(&path).unwrap(),"keep");
    assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(),1);
    let fresh=dir.path().join("fresh.json");
    let cancel=Cancel::default();assert!(cancel.cancel());
    assert!(save(dir.path(),"local",filter(),Format::Json,&fresh,&cancel).is_err());
    assert!(!fresh.exists());
    assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(),1);
}
#[test]
fn completed_publication_wins_late_cancellation() {
    let dir=tempfile::tempdir().unwrap();let path=dir.path().join("empty.csv");
    let cancel=Cancel::default();
    assert_eq!(save(dir.path(),"local",filter(),Format::Csv,&path,&cancel).unwrap().rows,0);
    assert!(path.exists());assert!(!cancel.cancel());
    assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(),1);
    assert!(save(dir.path(),"local",filter(),Format::Csv,&dir.path().join("external-history.sqlite3"),&Cancel::default()).is_err());
}

#[path="browse/grouped.rs"] mod grouped;

#[path="browse/deletion.rs"] mod deletion;
