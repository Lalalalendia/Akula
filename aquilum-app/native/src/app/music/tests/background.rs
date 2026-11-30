use super::*;
use super::super::{background::{Background,RailState},history::Phase};
use akula_music_storage::external::ExternalHistory;

fn drive(c:&mut Controller,done:impl Fn(&Controller)->bool) {
    let end=Instant::now()+Duration::from_secs(8);
    while !done(c) {
        assert!(Instant::now()<end,"background controller timeout");
        let due=c.deadline().expect("background controller deadline");
        thread::sleep(Duration::from_millis(10));c.poll(due);
    }
}
fn has_background(c:&Controller)->bool {
    let (_,ids)=layout::card(&c.model);
    ids.actions.iter().any(|(_,a)|matches!(a,Action::Background))
}
fn ready_recording(c:&mut Controller,s:Token,w:&Witness) {
    let before=w.statuses.load(Ordering::Acquire);
    assert!(c.action(Intent::Persist(s),Instant::now()));
    drive(c,|c|c.model.history.phase==Phase::Recording
        && w.statuses.load(Ordering::Acquire)==before+1 && c.model.pending.is_none());
}
fn drive_parked(bg:&mut Background,done:impl Fn(&Background)->bool) {
    let end=Instant::now()+Duration::from_secs(8);
    while !done(bg) {
        assert!(Instant::now()<end,"background observation timeout");
        let due=bg.deadline().expect("parked deadline");
        thread::sleep(Duration::from_millis(10));bg.poll(due);
    }
}

#[test]
fn background_requires_separate_active_persistence_and_explicit_transfer() {
    let dir=tempfile::tempdir().unwrap();
    let w=Arc::new(Witness::default());
    let mut c=start(w.clone(),None).with_history_directory(dir.path().to_path_buf());
    let mut bg=Background::default();let s=select(&mut c,0);
    assert!(!has_background(&c));
    c=bg.park(c).unwrap_err();
    assert!(c.action(Intent::Confirm(s),Instant::now()));wait(&mut c);
    assert!(!has_background(&c));
    assert!(c.action(Intent::Observe(s,true),Instant::now()));drain_request(&mut c);
    assert!(!has_background(&c));
    c=bg.park(c).unwrap_err();
    assert_eq!(bg.state(),None);assert!(bg.deadline().is_none());
    assert!(!dir.path().join("external-history.sqlite3").exists());
    assert!(c.action(Intent::Observe(s,false),Instant::now()));
    ready_recording(&mut c,s,&w);
    assert!(has_background(&c));
    assert!(bg.park(c).is_ok());
    assert_eq!(bg.state(),Some(RailState::Recording));
    let mut c=bg.take().unwrap();
    assert_eq!(c.model.selected.as_ref().unwrap().token,s);
    assert_eq!(bg.state(),None);
    c.request_close(Instant::now());drive(&mut c,|c|!c.history_busy());
    assert_eq!(c.model.history.phase,Phase::Saved);assert!(c.deadline().is_none());
    assert_eq!(w.controls.load(Ordering::Acquire),0);
    mini_player_contract();
    mini_recording_contract();
}

#[test]
fn parked_controller_commits_and_reopens_the_same_session_without_new_commands() {
    let dir=tempfile::tempdir().unwrap();
    let w=Arc::new(Witness::default());
    let mut c=start(w.clone(),None).with_history_directory(dir.path().to_path_buf());
    let s=approve(&mut c,0);w.playing.store(true,Ordering::Release);
    ready_recording(&mut c,s,&w);
    let initial=w.statuses.load(Ordering::Acquire);
    let mut bg=Background::default();assert!(bg.park(c).is_ok());
    w.position.store(50_000_000,Ordering::Release);
    drive_parked(&mut bg,|b|b.committed()==Some(1));
    assert_eq!(w.statuses.load(Ordering::Acquire),initial+1);
    let mut c=bg.take().unwrap();
    assert!(c.model.observing);assert_eq!(c.model.selected.as_ref().unwrap().token,s);
    assert_eq!(c.model.history.committed,1);
    assert!(c.action(Intent::Observe(s,false),Instant::now()));
    drive(&mut c,|c|!c.history_busy());
    assert_eq!(c.model.history.phase,Phase::Saved);
    assert_eq!(w.controls.load(Ordering::Acquire),0);
    drop(c);
    let db=ExternalHistory::open(&dir.path().join("external-history.sqlite3")).unwrap();
    let saved=db.totals("local",0,i64::MAX).unwrap();
    assert_eq!(saved.observations,1);assert!((1..=5000).contains(&saved.estimated_ms));
}

#[test]
fn parked_session_loss_stops_without_switching_and_clears_all_deadlines() {
    let dir=tempfile::tempdir().unwrap();
    let w=Arc::new(Witness::default());
    let mut c=start(w.clone(),None).with_history_directory(dir.path().to_path_buf());
    let s=approve(&mut c,0);
    ready_recording(&mut c,s,&w);
    let mut bg=Background::default();assert!(bg.park(c).is_ok());
    let initial=w.statuses.load(Ordering::Acquire);w.gone.store(true,Ordering::Release);
    drive_parked(&mut bg,|b|b.state()==Some(RailState::Stopped));
    assert!(bg.deadline().is_none());
    assert_eq!(w.statuses.load(Ordering::Acquire),initial+1);
    assert!(!bg.poll(Instant::now()+Duration::from_secs(60)));
    assert_eq!(w.statuses.load(Ordering::Acquire),initial+1);
    assert_eq!(w.controls.load(Ordering::Acquire),0);
    let mut c=bg.take().unwrap();
    assert!(!c.model.observing);assert!(c.model.selected.is_none());
    assert!(!c.action(Intent::Observe(s,true),Instant::now()));
    assert_eq!(c.model.history.phase,Phase::Saved);
    assert!(!has_background(&c));
    assert!(bg.park(c).is_err());
    bg.shutdown(Instant::now());
    assert_eq!(bg.state(),None);
}

fn mini_player_contract() {
    let dir=tempfile::tempdir().unwrap();
    let w=Arc::new(Witness::default());
    let mut c=start(w.clone(),None).with_history_directory(dir.path().to_path_buf());
    let s=select(&mut c,0);
    let mut bg=Background::default();
    let offered=|c:&Controller|layout::card(&c.model).1.actions.iter().any(|(_,a)|matches!(a,Action::Mini));
    assert!(!offered(&c));
    c=bg.park_mini(c,Instant::now()).unwrap_err();
    assert!(c.action(Intent::Confirm(s),Instant::now()));wait(&mut c);
    assert!(offered(&c));
    assert!(bg.park_mini(c,Instant::now()).is_ok());
    assert!(bg.mini_widget().is_some());assert_eq!(bg.state(),None);
    assert!(bg.deadline().is_some());
    assert!(!bg.mini_control(Intent::List,Instant::now()));
    assert!(bg.mini_control(Intent::Control(s,Control::Next),Instant::now()));
    assert!(!bg.mini_control(Intent::Control(s,Control::Next),Instant::now()));
    let mut c=bg.take().unwrap();
    assert!(bg.mini_widget().is_none());assert_eq!(c.model.selected.as_ref().unwrap().token,s);
    c.set_foreground_live(false,Instant::now());drain_request(&mut c);
    assert_eq!(w.controls.load(Ordering::Acquire),1);
    assert!(!c.model.observing && !c.model.observation_used);
    assert!(bg.park_mini(c,Instant::now()).is_ok());
    w.gone.store(true,Ordering::Release);
    drive_parked(&mut bg,|b|b.deadline().is_none());
    assert!(bg.mini_widget().is_some());
    assert!(!bg.mini_control(Intent::Control(s,Control::Next),Instant::now()));
    bg.dismiss_mini(Instant::now());
    assert!(bg.mini_widget().is_none() && bg.deadline().is_none());
    assert_eq!(w.controls.load(Ordering::Acquire),1);
    assert!(!dir.path().join("external-history.sqlite3").exists());
}

fn mini_recording_contract() {
    let dir=tempfile::tempdir().unwrap();
    let w=Arc::new(Witness::default());
    let mut c=start(w.clone(),None).with_history_directory(dir.path().to_path_buf());
    let s=approve(&mut c,0);w.playing.store(true,Ordering::Release);
    ready_recording(&mut c,s,&w);
    let initial=w.statuses.load(Ordering::Acquire);
    assert!(layout::card(&c.model).1.actions.iter().any(|(_,a)|matches!(a,Action::Mini)));
    let mut bg=Background::default();assert!(bg.park_mini(c,Instant::now()).is_ok());
    assert!(bg.has_mini());assert_eq!(bg.state(),Some(RailState::Recording));
    assert!(bg.mini_widget().is_some());
    assert!(!bg.mini_control(Intent::Observe(s,true),Instant::now()));
    assert!(!bg.mini_control(Intent::Persist(s),Instant::now()));
    w.position.store(50_000_000,Ordering::Release);
    drive_parked(&mut bg,|b|b.committed()==Some(1));
    assert_eq!(w.statuses.load(Ordering::Acquire),initial+1);
    assert!(bg.mini_control(Intent::Control(s,Control::Next),Instant::now()));
    assert!(!bg.mini_control(Intent::Control(s,Control::Next),Instant::now()));
    bg.dismiss_mini(Instant::now());
    assert!(!bg.has_mini());assert_eq!(bg.state(),Some(RailState::Recording));
    assert!(bg.mini_widget().is_none());
    let mut c=bg.take().unwrap();
    assert!(c.model.observing);assert_eq!(c.model.selected.as_ref().unwrap().token,s);
    drain_request(&mut c);assert_eq!(w.controls.load(Ordering::Acquire),1);
    assert!(bg.park_mini(c,Instant::now()).is_ok());
    assert!(bg.mini_control(Intent::Observe(s,false),Instant::now()));
    assert_eq!(bg.state(),Some(RailState::Draining));
    bg.dismiss_mini(Instant::now());
    assert!(!bg.has_mini());assert_eq!(bg.state(),Some(RailState::Draining));
    drive_parked(&mut bg,|b|b.state()==Some(RailState::Stopped));
    let c=bg.take().unwrap();assert!(!c.model.observing);
    assert_eq!(c.model.history.phase,Phase::Saved);assert!(c.deadline().is_none());
    assert_eq!(c.model.history.committed,1);drop(c);
    let db=ExternalHistory::open(&dir.path().join("external-history.sqlite3")).unwrap();
    let saved=db.totals("local",0,i64::MAX).unwrap();
    assert_eq!(saved.observations,1);assert!((1..=5000).contains(&saved.estimated_ms));
    assert_eq!(w.controls.load(Ordering::Acquire),1);
}
