use super::*;
use super::super::history::{History,Phase};
use akula_music_storage::external::{ExternalHistory,ExternalTotals};

fn drive(c:&mut Controller,done:impl Fn(&Controller)->bool) {
    let end=Instant::now()+Duration::from_secs(8);
    while !done(c) {
        assert!(Instant::now()<end,"history controller timeout");
        let due=c.deadline().expect("history work has no deadline");
        thread::sleep(Duration::from_millis(10));
        c.poll(due);
    }
}
fn has_persist(c:&Controller)->bool {
    let (_,ids)=layout::card(&c.model);
    ids.actions.iter().any(|(_,a)|matches!(a,Action::Worker(Intent::Persist(_))))
}
fn database(dir:&std::path::Path)->std::path::PathBuf {dir.join("external-history.sqlite3")}

#[test]
fn persistence_is_a_separate_explicit_opt_in() {
    let dir=tempfile::tempdir().unwrap();
    let w=Arc::new(Witness::default());
    let mut c=start(w,None).with_history_directory(dir.path().to_path_buf());
    let s=select(&mut c,0);
    assert!(!has_persist(&c));
    assert!(!c.action(Intent::Persist(s),Instant::now()));
    assert!(c.action(Intent::Confirm(s),Instant::now()));wait(&mut c);
    assert!(has_persist(&c));
    assert!(c.action(Intent::Observe(s,true),Instant::now()));
    drain_request(&mut c);
    assert!(!has_persist(&c));
    assert!(!c.action(Intent::Persist(s),Instant::now()));
    assert!(!database(dir.path()).exists());
    assert!(c.action(Intent::Observe(s,false),Instant::now()));
    assert!(has_persist(&c));
    assert!(!database(dir.path()).exists());
    assert!(c.action(Intent::Persist(s),Instant::now()));
    c.request_close(Instant::now());
    drive(&mut c,|c|!c.history_busy());
    assert_eq!(c.model.history.phase,Phase::Saved);
    assert_eq!(ExternalHistory::open(&database(dir.path())).unwrap()
        .totals("local",0,i64::MAX).unwrap(),ExternalTotals::default());
}

#[test]
fn selected_player_progress_is_committed_and_reopens() {
    let dir=tempfile::tempdir().unwrap();
    let w=Arc::new(Witness::default());
    let mut c=start(w.clone(),None).with_history_directory(dir.path().to_path_buf());
    let s=approve(&mut c,0);
    w.playing.store(true,Ordering::Release);
    let initial=w.statuses.load(Ordering::Acquire);
    assert!(c.action(Intent::Persist(s),Instant::now()));
    drive(&mut c,|c|c.model.history.phase==Phase::Recording
        && w.statuses.load(Ordering::Acquire)==initial+1 && c.model.pending.is_none());
    assert_eq!(c.model.history.committed,0);
    w.position.store(50_000_000,Ordering::Release);
    drive(&mut c,|c|c.model.history.committed==1);
    assert_eq!(c.model.history.admitted,1);
    assert_eq!(w.controls.load(Ordering::Acquire),0);
    assert!(c.action(Intent::Observe(s,false),Instant::now()));
    drive(&mut c,|c|!c.history_busy());
    assert_eq!(c.model.history.phase,Phase::Saved);
    assert!(c.deadline().is_none());
    drop(c);
    let db=ExternalHistory::open(&database(dir.path())).unwrap();
    let saved=db.totals("local",0,i64::MAX).unwrap();
    assert_eq!(saved.observations,1);
    assert_eq!(saved.distinct_labels,1);
    assert!((1..=5000).contains(&saved.estimated_ms));
}

#[test]
fn failed_history_does_not_prevent_volatile_statistics() {
    let dir=tempfile::tempdir().unwrap();
    let w=Arc::new(Witness::default());
    let mut c=start(w,None).with_history_directory(dir.path().join("missing"));
    let s=approve(&mut c,0);
    assert!(c.action(Intent::Persist(s),Instant::now()));
    drive(&mut c,|c|!c.history_busy());
    assert_eq!(c.model.history.phase,Phase::Failed);
    assert!(!c.model.observing);
    assert!(c.action(Intent::Observe(s,true),Instant::now()));
    drain_request(&mut c);
    assert!(c.model.observing);
    assert!(c.action(Intent::Observe(s,false),Instant::now()));
    assert!(c.deadline().is_none());
}

#[test]
fn stop_drains_a_captured_but_not_yet_admitted_receipt() {
    let dir=tempfile::tempdir().unwrap();
    let mut h=History::default();
    h.configure(dir.path().to_path_buf());
    assert!(h.start(Instant::now()));
    let end=Instant::now()+Duration::from_secs(8);
    while h.view().phase==Phase::Opening {
        assert!(Instant::now()<end);
        h.poll(Instant::now());
        thread::sleep(Duration::from_millis(5));
    }
    assert_eq!(h.view().phase,Phase::Recording);
    h.capture(&status("player".into()),4900,Instant::now());
    assert_eq!(h.view().admitted,0);
    h.stop(Instant::now());
    while h.busy() {
        assert!(Instant::now()<end);
        h.poll(Instant::now());
        thread::sleep(Duration::from_millis(5));
    }
    assert_eq!(h.view().phase,Phase::Saved);
    assert_eq!(h.view().admitted,1);
    assert_eq!(h.view().committed,1);
    let db=ExternalHistory::open(&database(dir.path())).unwrap();
    assert_eq!(db.totals("local",0,i64::MAX).unwrap(),ExternalTotals{
        estimated_ms:4900,observations:1,distinct_labels:1});
}
