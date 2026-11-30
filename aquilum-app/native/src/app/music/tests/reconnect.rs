use super::*;

fn offered(c:&Controller)->bool {
    layout::card(&c.model).1.actions.iter().any(|(_,a)|
        matches!(a,Action::Worker(Intent::Reconnect)))
}

pub(super) fn after_timeout(c:&mut Controller,old:Token,old_witness:&Witness) {
    assert!(offered(c));
    let history=c.model.history;
    // Busy or unavailable admission stays fail-closed and can be retried.
    assert!(c.reconnect_with(Instant::now(),||Err(())));
    assert_eq!(c.model.notice,Notice::Unavailable);
    assert!(offered(c));
    assert!(c.deadline().is_none());
    let fresh=Arc::new(Witness::default());
    let w=fresh.clone();
    let worker=ExternalWorker::spawn(move||Ok(Fake{witness:w,selected:None,block:None})).unwrap();
    assert!(c.reconnect_with(Instant::now(),||Ok(worker.into())));
    assert!(!offered(c));
    assert!(!c.action(Intent::Reconnect,Instant::now()));
    assert!(!c.action(Intent::Control(old,Control::Next),Instant::now()));
    wait(c);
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
