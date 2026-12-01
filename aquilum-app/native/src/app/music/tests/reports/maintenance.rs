use super::*;
use super::super::super::maintenance::{Request as ClearRequest,View as ClearView};
use akula_music_storage::external::writer::{ExternalWriter,State,OwnedObservation};

fn clear(c:&mut Controller,request:ClearRequest)->bool {
    c.action(Intent::Maintenance(request),Instant::now())
}
fn visible(c:&Controller,request:ClearRequest)->bool {
    let (_,ids)=layout::card(&c.model);
    ids.actions.iter().any(|(_,a)|matches!(a,Action::Worker(Intent::Maintenance(r)) if *r==request))
}
fn arm(c:&mut Controller)->u64 {
    if c.model.section!=Section::History{assert!(c.action(Intent::Show(Section::History),Instant::now()));}
    assert!(visible(c,ClearRequest::Arm));assert!(clear(c,ClearRequest::Arm));
    let ClearView::Confirm(token)=c.model.maintenance else {panic!("missing confirmation");};
    assert!(visible(c,ClearRequest::Confirm(token)));assert!(visible(c,ClearRequest::Cancel(token)));
    assert!(!c.action(Intent::Show(Section::Player),Instant::now()));
    assert!(!layout::card(&c.model).1.actions.iter().any(|(_,a)|matches!(a,Action::Worker(Intent::Show(_)))));
    token
}
fn await_clear(c:&mut Controller) {
    let end=Instant::now()+Duration::from_secs(8);
    while c.model.maintenance==ClearView::Running {
        assert!(Instant::now()<end,"history deletion deadline");
        c.poll(Instant::now());thread::sleep(Duration::from_millis(2));
    }
}
fn saved(seq:i64)->Observation<'static> {
    Observation{seq,observed_at_ms:Local::now().timestamp_millis()-1000,estimated_ms:4900,
        source:"player",title:"track",artist:"artist",album:"album"}
}

#[test]
fn deletion_requires_current_explicit_confirmation_and_cancel_is_nonmutating() {
    let dir=tempfile::tempdir().unwrap();
    let path=dir.path().join("external-history.sqlite3");
    let mut db=ExternalHistory::open(&path).unwrap();
    let id=db.begin("local").unwrap();db.append("local",id,saved(1)).unwrap();drop(db);
    let mut c=start(Arc::new(Witness::default()),None).with_history_directory(dir.path().to_path_buf());
    assert!(!clear(&mut c,ClearRequest::Confirm(1)));
    let token=arm(&mut c);
    assert!(!clear(&mut c,ClearRequest::Confirm(token+1)));
    assert!(!c.action(Intent::Report(Request::Refresh),Instant::now()));
    assert!(!c.action(Intent::List,Instant::now()));
    assert!(clear(&mut c,ClearRequest::Cancel(token)));
    let current=arm(&mut c);assert_ne!(current,token);
    assert!(!clear(&mut c,ClearRequest::Confirm(token)));
    assert!(clear(&mut c,ClearRequest::Cancel(current)));
    assert_eq!(c.model.maintenance,ClearView::Idle);
    assert_eq!(ExternalHistory::open(&path).unwrap().totals("local",0,i64::MAX).unwrap().observations,1);
}

#[test]
fn confirmed_clear_invalidates_cached_dashboard_and_reopens_empty_history() {
    let _serial=SERIAL.lock().unwrap_or_else(|e|e.into_inner());
    let dir=tempfile::tempdir().unwrap();let path=dir.path().join("external-history.sqlite3");
    let mut db=ExternalHistory::open(&path).unwrap();
    let id=db.begin("local").unwrap();db.append("local",id,saved(1)).unwrap();drop(db);
    let w=Arc::new(Witness::default());
    let mut c=start(w.clone(),None).with_history_directory(dir.path().to_path_buf());
    let s=approve(&mut c,0);
    assert!(c.action(Intent::Report(Request::Refresh),Instant::now()));await_report(&mut c);
    assert!(c.action(Intent::Report(Request::Select(Period::AllTime)),Instant::now()));
    assert_eq!(c.model.report.totals().unwrap().observations,1);
    let token=arm(&mut c);assert!(clear(&mut c,ClearRequest::Confirm(token)));
    assert_eq!(c.model.maintenance,ClearView::Running);
    assert!(c.model.report.report.is_none());
    assert!(!c.action(Intent::Persist(s),Instant::now()));
    assert!(!c.action(Intent::Observe(s,true),Instant::now()));
    assert!(!c.action(Intent::Report(Request::Refresh),Instant::now()));
    assert!(!clear(&mut c,ClearRequest::Confirm(token)));
    await_clear(&mut c);
    let ClearView::Done(receipt)=c.model.maintenance else{panic!("clear failed: {:?}",c.model.maintenance);};
    assert_eq!(receipt.observations_deleted,1);
    assert!(c.model.report.report.is_none());assert!(!c.model.observing);
    assert_eq!(c.model.history.committed,0);assert!(c.deadline().is_none());
    release_reader(dir.path());
    assert!(c.action(Intent::Report(Request::Refresh),Instant::now()));await_report(&mut c);
    assert_eq!(c.model.report.totals().unwrap().observations,0);
    assert!(c.model.report.ranking().unwrap().entries.is_empty());
    assert_eq!(w.controls.load(Ordering::Acquire),0);
    drop(c);release_reader(dir.path());
    let mut db=ExternalHistory::open(&path).unwrap();
    assert!(db.append("local",id,saved(2)).is_err());
    assert_eq!(db.totals("local",0,i64::MAX).unwrap().observations,0);
}

#[test]
fn another_recorder_refuses_clear_without_losing_its_committed_data() {
    let _serial=SERIAL.lock().unwrap_or_else(|e|e.into_inner());
    let dir=tempfile::tempdir().unwrap();let path=dir.path().join("external-history.sqlite3");
    let mut w=ExternalWriter::spawn(dir.path().to_path_buf(),"local".into()).unwrap();
    let end=Instant::now()+Duration::from_secs(8);
    while !matches!(w.state(),Some(State::Ready(_))) {
        assert!(Instant::now()<end);thread::sleep(Duration::from_millis(2));
    }
    let receipt=OwnedObservation::new(saved(1)).unwrap();
    loop {
        match w.try_append(&receipt) {
            Ok(())=>break,Err(akula_music_storage::external::writer::WriterError::Busy)=>{},
            Err(e)=>panic!("append: {e:?}"),
        }
        assert!(Instant::now()<end);thread::sleep(Duration::from_millis(2));
    }
    let mut c=start(Arc::new(Witness::default()),None).with_history_directory(dir.path().to_path_buf());
    let token=arm(&mut c);assert!(clear(&mut c,ClearRequest::Confirm(token)));await_clear(&mut c);
    assert_eq!(c.model.maintenance,ClearView::Busy);
    assert!(c.deadline().is_none());
    w.close();
    while !w.join_finished().unwrap(){assert!(Instant::now()<end);thread::sleep(Duration::from_millis(2));}
    assert!(matches!(w.state(),Some(State::Closed(_))));
    assert_eq!(ExternalHistory::open(&path).unwrap().totals("local",0,i64::MAX).unwrap().observations,1);
}

#[test]
fn local_active_observation_and_writer_opening_block_deletion_admission() {
    let dir=tempfile::tempdir().unwrap();
    let mut c=start(Arc::new(Witness::default()),None).with_history_directory(dir.path().to_path_buf());
    let s=approve(&mut c,0);
    assert!(c.action(Intent::Observe(s,true),Instant::now()));drain_request(&mut c);
    assert!(c.action(Intent::Show(Section::History),Instant::now()));
    assert!(!visible(&c,ClearRequest::Arm));assert!(!clear(&mut c,ClearRequest::Arm));
    assert!(c.action(Intent::Observe(s,false),Instant::now()));
    assert!(c.action(Intent::Persist(s),Instant::now()));
    assert!(!visible(&c,ClearRequest::Arm));assert!(!clear(&mut c,ClearRequest::Arm));
    c.request_close(Instant::now());wait(&mut c);
    assert!(!c.history_busy());assert!(!c.model.observing);
}
