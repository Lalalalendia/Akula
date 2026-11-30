use akula_music_wasapi_lab::external::{Capabilities,Control,MAX_SESSIONS,ProbeError,Selection,seek_ticks};

#[test]
fn explicit_selection_required_and_listing_invalidates_old_choice(){
    let mut s=Selection::new();
    s.replace(vec![10,20]).unwrap();
    assert_eq!(s.live(&[10,20]),Err(ProbeError::NoSelection));
    s.choose(1).unwrap();
    assert_eq!(s.live(&[20,10]),Ok(&20));
    s.replace(vec![30,40]).unwrap();
    assert_eq!(s.live(&[30,40]),Err(ProbeError::NoSelection));
}
#[test]
fn no_fallback_when_selected_object_disappears_or_is_ambiguous(){
    let mut s=Selection::new();
    s.replace(vec![10,20]).unwrap();s.choose(0).unwrap();
    assert_eq!(s.live(&[20]),Err(ProbeError::SessionGone));
    assert_eq!(s.live(&[10,10]),Err(ProbeError::SessionGone));
}
#[test]
fn invalid_index_clears_previous_choice(){
    let mut s=Selection::new();
    s.replace(vec![1]).unwrap();s.choose(0).unwrap();
    assert_eq!(s.choose(1),Err(ProbeError::InvalidSelection));
    assert_eq!(s.live(&[1]),Err(ProbeError::NoSelection));
}
#[test]
fn oversized_catalog_fails_closed(){
    let mut s=Selection::new();
    s.replace(vec![1]).unwrap();s.choose(0).unwrap();
    assert_eq!(s.live(&vec![1;MAX_SESSIONS+1]),Err(ProbeError::TooManySessions));
    assert_eq!(s.replace(vec![1;MAX_SESSIONS+1]),Err(ProbeError::TooManySessions));
    assert_eq!(s.live(&[1]),Err(ProbeError::NoSelection));
}
#[test]
fn commands_follow_advertised_capabilities(){
    let c=Capabilities{play:true,next:true,..Capabilities::default()};
    assert!(c.permits(Control::Play));assert!(c.permits(Control::Next));
    assert!(!c.permits(Control::Pause));assert!(!c.permits(Control::Previous));
    assert!(!c.permits(Control::SeekMs(0)));
}
#[test]
fn seek_ticks_checks_units_and_bounds(){
    assert_eq!(seek_ticks(1500,10_000_000,20_000_000),Ok(15_000_000));
    assert_eq!(seek_ticks(1000,10_000_000,20_000_000),Ok(10_000_000));
    for n in [0,2001,u64::MAX] {assert_eq!(seek_ticks(n,10_000_000,20_000_000),Err(ProbeError::InvalidSeek));}
    assert_eq!(seek_ticks(0,0,0),Err(ProbeError::InvalidSeek));
    assert_eq!(seek_ticks(0,-1,100),Err(ProbeError::InvalidSeek));
}

#[cfg(windows)]
#[test]
fn yandex_uia_script_refuses_stale_and_ambiguous_control_offline() {
    use std::{path::Path,process::Command};
    let script=Path::new(env!("CARGO_MANIFEST_DIR")).join("scripts").join("yandex-ui-controls.ps1");
    let output=Command::new("powershell.exe")
        .args(["-NoProfile","-NonInteractive","-STA","-File"])
        .arg(&script).arg("-SelfTest").output().expect("Windows PowerShell");
    assert!(output.status.success(),"UIA contract failed: {}",String::from_utf8_lossy(&output.stderr));
    assert!(String::from_utf8_lossy(&output.stdout).contains("AKULA_YANDEX_UI_CONTRACT_PASS"));
}
