use super::*;
use akula_music::external::modes::{PlaybackModes,ModeRequest,RepeatMode};

pub(super) fn contract() {
    let w=Arc::new(Witness::default());
    *w.modes.lock().unwrap()=PlaybackModes{shuffle:Some(false),repeat:Some(RepeatMode::Off),can_shuffle:true,can_repeat:true};
    let mut c=start(w.clone(),None);
    let s=select(&mut c,0);
    let shuffle=Control::Mode(ModeRequest::Shuffle(true));
    let repeat=Control::Mode(ModeRequest::Repeat(RepeatMode::List));
    assert!(!controls_in_card(&c).contains(&shuffle));
    assert!(!c.action(Intent::Control(s,shuffle),Instant::now()));
    assert!(c.action(Intent::Confirm(s),Instant::now()));wait(&mut c);
    assert!(controls_in_card(&c).contains(&shuffle));
    assert!(controls_in_card(&c).contains(&repeat));
    assert!(c.action(Intent::Control(s,shuffle),Instant::now()));
    assert!(!controls_in_card(&c).contains(&shuffle));
    assert!(!c.action(Intent::Control(s,repeat),Instant::now()));
    wait(&mut c);
    assert_eq!(w.controls.load(Ordering::Acquire),1);
    assert_eq!(c.model.selected.as_ref().unwrap().status.modes.shuffle,Some(true));
    assert!(controls_in_card(&c).contains(&Control::Mode(ModeRequest::Shuffle(false))));
    assert!(c.action(Intent::Control(s,repeat),Instant::now()));wait(&mut c);
    assert_eq!(c.model.selected.as_ref().unwrap().status.modes.repeat,Some(RepeatMode::List));
    w.modes.lock().unwrap().repeat=None;
    assert!(c.action(Intent::Status(s),Instant::now()));wait(&mut c);
    assert!(!controls_in_card(&c).iter().any(|cmd|matches!(cmd,Control::Mode(ModeRequest::Repeat(_)))));
    assert!(!c.action(Intent::Control(s,repeat),Instant::now()));
    let mut bg=super::super::background::Background::default();
    assert!(bg.park_mini(c,Instant::now()).is_ok());
    let off=Control::Mode(ModeRequest::Shuffle(false));
    assert!(bg.mini_widget().is_some());
    assert!(bg.mini_control(Intent::Control(s,off),Instant::now()));
    let mut c=bg.take().unwrap();c.set_foreground_live(false,Instant::now());wait(&mut c);
    assert_eq!(c.model.selected.as_ref().unwrap().status.modes.shuffle,Some(false));
    assert_eq!(w.controls.load(Ordering::Acquire),3);
}
