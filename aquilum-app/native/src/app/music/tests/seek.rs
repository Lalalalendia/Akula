use super::*;
use super::super::layout::player::{seek_window,time_label};

pub(super) fn player_seek_window(s:&MediaStatus) {
    assert_eq!(seek_window(s),Some((0,60_000,30_000)));
    let mut v=s.clone();
    v.min_seek_ticks=10_001;v.max_seek_ticks=300_019_999;v.position_ticks=10_001;
    assert_eq!(seek_window(&v),Some((2,30_001,2)));
    v.position_ticks=v.max_seek_ticks;
    assert_eq!(seek_window(&v),Some((2,30_001,30_001)));
    v.position_ticks=v.max_seek_ticks+1;assert!(seek_window(&v).is_none());
    v.position_ticks=0;v.min_seek_ticks=-1;assert!(seek_window(&v).is_none());
    v.min_seek_ticks=0;v.max_seek_ticks=9999;assert!(seek_window(&v).is_none());
    v.max_seek_ticks=i64::MAX;v.position_ticks=i64::MAX;
    let (_,hi,pos)=seek_window(&v).unwrap();
    assert_eq!(hi,pos);assert!(akula_music::external::seek_ticks(hi,0,i64::MAX).is_ok());
    v.capabilities.seek=false;assert!(seek_window(&v).is_none());
    // Real media-item duration does not depend on the seekable window.
    assert!(time_label(s).starts_with("00:30 / 01:30"));
    v=s.clone();v.capabilities.seek=false;assert!(seek_window(&v).is_none());
    assert!(time_label(&v).starts_with("00:30 / 01:30"));
    v.track_timing=akula_music::external::TrackTiming::new(100_000_000,1_000_000_000);
    assert!(time_label(&v).starts_with("00:20 / 01:30"));
    v.position_ticks=0;assert!(!time_label(&v).contains(" / "));
    v=s.clone();v.track_timing=None;assert!(!time_label(&v).contains(" / "));
    relative_seek_bounds(s);
    pulse::contract();
}

fn relative_seek_bounds(s:&MediaStatus) {
    fn targets(s:&MediaStatus)->Vec<u64> {
        layout::controls(s).into_iter().filter_map(|(_,cmd)|match cmd {
            Control::SeekMs(ms)=>Some(ms),_=>None,
        }).collect()
    }
    let mut v=s.clone();
    for (pos,expected) in [
        (0,vec![15_000]),(10_000_000,vec![0,16_000]),
        (300_000_000,vec![15_000,45_000]),
        (590_000_000,vec![44_000,60_000]),(600_000_000,vec![45_000]),
        (610_000_000,vec![]),(-1,vec![]),
    ] {
        v.position_ticks=pos;
        let actual=targets(&v);
        assert_eq!(actual,expected);
        assert!(actual.into_iter().all(|ms|
            akula_music::external::seek_ticks(ms,v.min_seek_ticks,v.max_seek_ticks).is_ok()));
    }
    // A nonzero, fractional window is rounded inward just like the slider.
    v.min_seek_ticks=10_001;v.max_seek_ticks=300_019_999;
    v.position_ticks=v.min_seek_ticks;assert_eq!(targets(&v),vec![15_002]);
    v.position_ticks=v.max_seek_ticks;assert_eq!(targets(&v),vec![15_001]);
    v.position_ticks=20_000_000;assert_eq!(targets(&v),vec![2,17_000]);
    v.capabilities.seek=false;assert!(targets(&v).is_empty());
    v.capabilities.seek=true;v.min_seek_ticks=-1;assert!(targets(&v).is_empty());
    v.min_seek_ticks=0;v.max_seek_ticks=i64::MAX;v.position_ticks=i64::MAX;
    let (_,hi,_)=seek_window(&v).unwrap();assert_eq!(targets(&v),vec![hi-15_000]);
}

#[path="seek/pulse.rs"] mod pulse;
