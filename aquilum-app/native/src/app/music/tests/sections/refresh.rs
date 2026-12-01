use super::*;
use super::super::super::layout::quiet;

pub(super) fn contract() {
    let dir=tempfile::tempdir().unwrap();
    let w=Arc::new(Witness::default());
    let mut c=start(w.clone(),None).with_history_directory(dir.path().to_path_buf());
    let token=approve(&mut c,0);
    let now=Instant::now();
    c.set_foreground_live(true,now);
    assert!(c.deadline().is_some());
    let reads=w.statuses.load(Ordering::Acquire);
    assert!(c.action(Intent::Show(Section::History),now));
    assert!(c.deadline().is_none());
    let before=quiet::snapshot(&c.model);
    assert!(before.is_some());
    assert!(!c.poll(now+Duration::from_secs(30)));
    assert!(before==quiet::snapshot(&c.model));
    assert_eq!(w.statuses.load(Ordering::Acquire),reads);
    assert!(offered(&c,Intent::Report(Report::Refresh)));
    assert!(offered(&c,Intent::Browse(Browse::Open)));
    // No media-driven rebuild of the catalog while a read is in flight.
    let now=Instant::now();
    assert!(c.action(Intent::Show(Section::Catalog),now));
    assert_eq!(c.deadline(),Some(now));
    let before=quiet::snapshot(&c.model);
    assert!(matches!(before,Some(quiet::Snapshot::Catalog(true))));
    w.playing.store(true,Ordering::Release);
    w.position.store(123_000_000,Ordering::Release);
    assert!(c.poll(now));
    assert!(c.model.pending.is_some());
    assert!(before==quiet::snapshot(&c.model));
    finish(&mut c);
    assert!(before==quiet::snapshot(&c.model));
    assert_eq!(w.statuses.load(Ordering::Acquire),reads+1);
    assert_eq!(c.model.selected.as_ref().unwrap().status.position_ticks,123_000_000);
    // Loss of selection is visible; no stale current-track shortcut survives.
    let due=c.deadline().unwrap();
    w.gone.store(true,Ordering::Release);
    assert!(c.poll(due));finish(&mut c);
    assert!(matches!(quiet::snapshot(&c.model),Some(quiet::Snapshot::Catalog(false))));
    assert!(c.model.selected.is_none());
    assert!(!c.action(Intent::Control(token,Control::Next),Instant::now()));
    c.set_foreground_live(false,Instant::now());
    assert!(c.deadline().is_none());
    assert_eq!(w.controls.load(Ordering::Acquire),0);

    // Independent recording remains active on History.
    let w=Arc::new(Witness::default());
    let mut c=start(w.clone(),None);
    let token=approve(&mut c,0);
    assert!(c.action(Intent::Observe(token,true),Instant::now()));finish(&mut c);
    c.set_foreground_live(true,Instant::now());
    assert!(c.action(Intent::Show(Section::History),Instant::now()));
    assert!(c.model.observing);
    let due=c.deadline().unwrap();
    let before=quiet::snapshot(&c.model);
    assert!(c.poll(due));finish(&mut c);
    assert!(c.model.observing);
    assert!(before==quiet::snapshot(&c.model));
    assert!(c.action(Intent::Observe(token,false),Instant::now()));
    assert!(c.deadline().is_none());
    assert!(before!=quiet::snapshot(&c.model));
}

fn finish(c:&mut Controller) {
    let end=Instant::now()+Duration::from_secs(8);
    while c.model.pending.is_some() {
        assert!(Instant::now()<end,"section refresh timeout");
        c.poll(c.deadline().unwrap());
        thread::sleep(Duration::from_millis(2));
    }
}
