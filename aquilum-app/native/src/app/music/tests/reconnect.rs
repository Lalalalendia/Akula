use super::*;

fn offered(c:&Controller)->bool {
    layout::card(&c.model).1.actions.iter().any(|(_,a)|
        matches!(a,Action::Worker(Intent::Reconnect)))
}

pub(super) fn after_timeout(c:&mut Controller,old:Token,old_witness:&Witness) {
    assert!(offered(c));
    let history=c.model.history;
    // A hidden/closed foreground must not start any helper.
    let now=Instant::now();
    c.set_foreground_live(true,now);
    assert_eq!(c.deadline(),Some(now+Duration::from_secs(1)));
    c.set_foreground_live(false,now);
    assert!(c.deadline().is_none());
    assert!(!c.poll_with(now+Duration::from_secs(30),||panic!("hidden recovery")));
    c.set_foreground_live(true,now);
    let mut at=now;
    // Failed admission gets exactly three bounded attempts.
    for secs in [1,3,10] {
        let due=at+Duration::from_secs(secs);
        assert_eq!(c.deadline(),Some(due));
        assert!(!c.poll_with(due-Duration::from_millis(1),||panic!("early recovery")));
        assert!(c.poll_with(due,||Err(())));
        assert_eq!(c.model.notice,Notice::Unavailable);
        assert!(offered(c));
        at=due;
    }
    assert!(c.deadline().is_none());
    assert!(!c.poll_with(at+Duration::from_secs(60),||panic!("unbounded recovery")));
    // Manual retry starts a new bounded cycle at the actual clock.
    let at=Instant::now();
    assert!(c.reconnect_with(at,||Err(())));
    assert_eq!(c.deadline(),Some(at+Duration::from_secs(1)));
    let fresh=Arc::new(Witness::default());
    let w=fresh.clone();
    let worker=ExternalWorker::spawn(move||Ok(Fake{witness:w,selected:None,block:None})).unwrap();
    let due=c.deadline().unwrap();
    assert!(c.poll_with(due,||Ok(worker.into())));
    assert!(!offered(c));
    assert!(!c.action(Intent::Reconnect,Instant::now()));
    assert!(!c.action(Intent::Control(old,Control::Next),Instant::now()));
    wait(c);
    c.set_foreground_live(false,Instant::now());
    assert!(c.model.idle());
    assert!(c.model.listing.is_some());
    assert!(c.model.selected.is_none());
    assert_eq!(c.model.history,history);
    assert!(!c.model.observing);
    assert!(!offered(c));
    let selection=select(c,0);
    assert_ne!(selection,old);
    assert!(!c.action(Intent::Control(selection,Control::Play),Instant::now()));
    assert!(!c.action(Intent::Confirm(old),Instant::now()));
    assert_eq!(fresh.controls.load(Ordering::Acquire),0);
    assert!(c.action(Intent::Confirm(selection),Instant::now()));wait(c);
    assert!(c.action(Intent::Control(selection,Control::Play),Instant::now()));wait(c);
    assert_eq!(fresh.controls.load(Ordering::Acquire),1);
    assert_eq!(old_witness.controls.load(Ordering::Acquire),1);
}
