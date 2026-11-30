use super::*;
use super::super::super::super::browse::DeleteState;
use akula_music_storage::external::report::history::RowKey;

fn token(c:&Controller)->u64 {
    match c.model.browser.deletion {DeleteState::Confirm{token,..}=>token,_=>panic!("no confirmation")}
}

#[test]
fn raw_delete_requires_matching_confirmation_and_invalidates_cached_totals() {
    let _serial=SERIAL.lock().unwrap_or_else(|e|e.into_inner());
    let dir=tempfile::tempdir().unwrap();
    let mut db=ExternalHistory::open(&dir.path().join("external-history.sqlite3")).unwrap();
    let id=db.begin("local").unwrap();
    for seq in 1..=4 {db.append("local",id,row(seq,seq*5000,"track")).unwrap();}
    drop(db);
    let mut c=start(Arc::new(Witness::default()),None).with_history_directory(dir.path().to_path_buf());
    assert!(c.action(Intent::Report(Request::Refresh),Instant::now()));await_report(&mut c);
    assert_eq!(c.model.report.report.as_ref().unwrap().report.totals.all_time.observations,4);
    assert!(act(&mut c,Browse::Open));settle(&mut c);
    let key=page(&c).entries[1].key;
    assert!(!act(&mut c,Browse::ArmDelete(RowKey{seq:999,..key})));
    assert!(visible(&c,Browse::ArmDelete(key)));
    assert!(act(&mut c,Browse::ArmDelete(key)));
    let old=token(&c);
    assert!(!act(&mut c,Browse::ConfirmDelete(old+1)));
    assert!(!act(&mut c,Browse::Grouped(true)));
    assert!(!c.edit_history_search("other"));
    assert!(!c.export_history(Format::Json,dir.path().join("out.json"),Instant::now()));
    assert!(act(&mut c,Browse::CancelDelete(old)));
    assert_eq!(page(&c).entries.len(),4);
    assert!(act(&mut c,Browse::ArmDelete(key)));
    let fresh=token(&c);assert_ne!(fresh,old);
    assert!(!act(&mut c,Browse::ConfirmDelete(old)));
    assert!(act(&mut c,Browse::ConfirmDelete(fresh)));
    assert!(c.model.browser.close_blocked());
    assert!(c.model.report.report.is_none());
    assert!(!act(&mut c,Browse::ConfirmDelete(fresh)));
    assert!(!act(&mut c,Browse::Back));
    wait(&mut c);
    assert_eq!(c.model.browser.deletion,DeleteState::Done(true));
    assert_eq!(page(&c).entries.len(),3);
    assert!(page(&c).entries.iter().all(|r|r.key!=key));
    assert!(act(&mut c,Browse::Back));settle(&mut c);
    assert!(c.action(Intent::Report(Request::Refresh),Instant::now()));await_report(&mut c);
    assert_eq!(c.model.report.report.as_ref().unwrap().report.totals.all_time.observations,3);
    drop(c);release_reader(dir.path());
}

#[test]
fn grouped_mode_has_no_individual_delete_and_stale_confirmation_cannot_replay() {
    let _serial=SERIAL.lock().unwrap_or_else(|e|e.into_inner());
    let dir=tempfile::tempdir().unwrap();
    let mut db=ExternalHistory::open(&dir.path().join("external-history.sqlite3")).unwrap();
    let id=db.begin("local").unwrap();
    db.append("local",id,row(1,5000,"track")).unwrap();drop(db);
    let mut c=start(Arc::new(Witness::default()),None).with_history_directory(dir.path().to_path_buf());
    assert!(act(&mut c,Browse::Open));settle(&mut c);
    let key=page(&c).entries[0].key;
    assert!(act(&mut c,Browse::ArmDelete(key)));let old=token(&c);
    assert!(act(&mut c,Browse::CancelDelete(old)));
    assert!(act(&mut c,Browse::Grouped(true)));settle(&mut c);
    assert!(!visible(&c,Browse::ArmDelete(key)));
    assert!(!act(&mut c,Browse::ArmDelete(key)));
    assert!(!act(&mut c,Browse::ConfirmDelete(old)));
    assert!(act(&mut c,Browse::Grouped(false)));settle(&mut c);
    assert_eq!(page(&c).entries[0].key,key);
    assert!(act(&mut c,Browse::Back));settle(&mut c);
    drop(c);release_reader(dir.path());
}
