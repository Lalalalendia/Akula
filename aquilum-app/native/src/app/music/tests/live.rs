use super::*;

fn finish_status(c:&mut Controller) {
    let end=Instant::now()+Duration::from_secs(8);
    while c.model.pending.is_some() {
        assert!(Instant::now()<end,"live status timeout");
        let at=c.deadline().unwrap();
        c.poll(at);thread::sleep(Duration::from_millis(2));
    }
}

// Exercise the normal foreground policy with the real bounded fake worker.
// The caller remains one of the existing mandatory native test functions.
pub(super) fn foreground_refresh() {
    let dir=tempfile::tempdir().unwrap();
    let w=Arc::new(Witness::default());
    let mut c=start(w.clone(),None).with_history_directory(dir.path().to_path_buf());
    c.set_foreground_live(true,Instant::now());
    assert!(c.deadline().is_none());
    let selected=select(&mut c,0);
    assert!(c.deadline().is_none());
    assert!(c.action(Intent::Confirm(selected),Instant::now()));
    drain_request(&mut c);
    let due=c.deadline().expect("confirmed foreground refresh");
    let reads=w.statuses.load(Ordering::Acquire);
    assert!(!c.poll(due-Duration::from_millis(1)));
    assert_eq!(w.statuses.load(Ordering::Acquire),reads);
    w.playing.store(true,Ordering::Release);
    w.position.store(123_000_000,Ordering::Release);
    assert!(c.poll(due));assert!(c.model.pending.is_some());
    assert!(!c.poll(due));finish_status(&mut c);
    let state=&c.model.selected.as_ref().unwrap().status;
    assert_eq!(state.playback,"playing");assert_eq!(state.position_ticks,123_000_000);
    assert_eq!(w.statuses.load(Ordering::Acquire),reads+1);
    assert_eq!(w.controls.load(Ordering::Acquire),0);
    assert!(!c.model.observing);assert!(!c.model.observation_used);
    assert!(!dir.path().join("external-history.sqlite3").exists());

    // A parked/closed foreground display stops issuing independent status reads.
    c.set_foreground_live(false,Instant::now());
    assert!(c.deadline().is_none());
    assert!(!c.poll(Instant::now()+Duration::from_secs(30)));
    assert_eq!(w.statuses.load(Ordering::Acquire),reads+1);
    c.set_foreground_live(true,Instant::now());

    // When the observer is explicitly active it owns the existing five-second
    // status cadence; the foreground timer must not submit another request.
    assert!(c.action(Intent::Observe(selected,true),Instant::now()));
    finish_status(&mut c);
    let observation_due=c.deadline().unwrap();
    let before=w.statuses.load(Ordering::Acquire);
    assert!(!c.poll(observation_due-Duration::from_secs(1)));
    assert_eq!(w.statuses.load(Ordering::Acquire),before);
    assert!(c.action(Intent::Observe(selected,false),Instant::now()));
    assert!(!c.model.observing);
    let due=c.deadline().expect("foreground refresh resumes after opt-out");

    // A lost or changed source permits read-only rediscovery, never auto-selection.
    w.changed_source.store(true,Ordering::Release);
    assert!(c.poll(due));finish_status(&mut c);
    assert!(c.model.selected.is_none());
    assert_eq!(c.model.notice,Notice::RequestFailed);
    let recovery=c.deadline().expect("bounded rediscovery");
    assert!(!c.poll(recovery-Duration::from_millis(1)));
    w.empty_list.store(true,Ordering::Release);
    assert!(c.poll_with(recovery,||panic!("healthy helper must be reused")));
    finish_status(&mut c);
    assert!(c.model.listing.as_ref().unwrap().1.is_empty());
    assert!(c.model.selected.is_none());
    let retry=c.deadline().expect("empty recovery list consumes bounded retry");
    assert!(!c.poll(retry-Duration::from_millis(1)));
    w.empty_list.store(false,Ordering::Release);
    assert!(c.poll_with(retry,||panic!("rediscovery must not spawn another helper")));
    finish_status(&mut c);
    assert_eq!(c.model.listing.as_ref().unwrap().1.len(),2);
    assert!(c.model.selected.is_none());
    assert!(!c.action(Intent::Control(selected,Control::Next),Instant::now()));
    assert!(c.deadline().is_none());
    assert_eq!(w.controls.load(Ordering::Acquire),0);
    assert!(!dir.path().join("external-history.sqlite3").exists());
}
