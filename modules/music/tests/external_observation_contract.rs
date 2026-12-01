use akula_music::external::{Capabilities,MediaStatus,observation::Observer};
use std::time::{Duration,Instant};

fn report(track:&str,position_ms:i64,playback:&'static str)->MediaStatus {
    MediaStatus{source:"player".into(),title:track.into(),artist:"artist".into(),
        album:"album".into(),playback,position_ticks:position_ms*10_000,
        min_seek_ticks:0,max_seek_ticks:2_000_000_000, track_timing:None, artwork:None,modes:Default::default(),capabilities:Capabilities::default()}
}
fn at(base:Instant,ms:u64)->Instant {base+Duration::from_millis(ms)}
fn observe(o:&mut Observer,base:Instant,t:u64,track:&str,pos:i64,playing:&'static str)->bool {
    o.observe(&report(track,pos,playing),at(base,t),at(base,t+100))
}

#[test]
fn timely_progress_is_capped_by_the_nonoverlapping_interval() {
    let b=Instant::now();let mut o=Observer::default();
    assert!(!observe(&mut o,b,0,"a",1000,"playing"));
    assert!(observe(&mut o,b,5000,"a",6000,"playing"));
    assert_eq!(o.summary().progress_ms,4900);
    assert_eq!(o.summary().distinct_labels,1);
    assert!(!observe(&mut o,b,5000,"a",6000,"playing"));
    assert_eq!(o.summary().progress_ms,4900);
}

#[test]
fn pause_buffering_and_unchanged_position_never_credit() {
    let b=Instant::now();let mut o=Observer::default();
    assert!(!observe(&mut o,b,0,"a",1000,"playing"));
    assert!(!observe(&mut o,b,5000,"a",1000,"playing"));
    assert!(!observe(&mut o,b,10000,"a",1000,"paused"));
    assert!(!observe(&mut o,b,15000,"a",9000,"playing"));
    assert!(!observe(&mut o,b,20000,"a",9000,"changing"));
    assert!(!observe(&mut o,b,25000,"a",9000,"playing"));
    assert_eq!(o.summary().progress_ms,0);
}

#[test]
fn jump_regression_and_known_controls_break_credit() {
    let b=Instant::now();let mut o=Observer::default();
    observe(&mut o,b,0,"a",1000,"playing");
    assert!(!observe(&mut o,b,5000,"a",61000,"playing"));
    assert!(!observe(&mut o,b,10000,"a",2000,"playing"));
    o.break_chain();
    assert!(!observe(&mut o,b,15000,"a",7000,"playing"));
    assert!(observe(&mut o,b,20000,"a",12000,"playing"));
    assert_eq!(o.summary().progress_ms,4900);
}

#[test]
fn track_and_source_changes_never_join_intervals() {
    let b=Instant::now();let mut o=Observer::default();
    observe(&mut o,b,0,"a",0,"playing");
    assert!(!observe(&mut o,b,5000,"b",5000,"playing"));
    assert!(observe(&mut o,b,10000,"b",10000,"playing"));
    let mut s=report("b",15000,"playing");s.source="other".into();
    assert!(!o.observe(&s,at(b,15000),at(b,15100)));
    s.position_ticks+=50_000_000;
    assert!(o.observe(&s,at(b,20000),at(b,20100)));
    assert_eq!(o.summary().progress_ms,9800);
    assert_eq!(o.summary().distinct_labels,2);
}

#[test]
fn slow_reads_long_gaps_invalid_clock_and_missing_identity_are_not_credit() {
    let b=Instant::now();let mut o=Observer::default();
    observe(&mut o,b,0,"a",0,"playing");
    assert!(!observe(&mut o,b,9000,"a",9000,"playing"));
    assert!(!o.observe(&report("a",14000,"playing"),at(b,14000),at(b,16000)));
    assert!(!observe(&mut o,b,20000,"a",20000,"playing"));
    assert!(!o.observe(&report("a",24000,"playing"),at(b,24000),at(b,23000)));
    assert!(!observe(&mut o,b,25000,"",25000,"playing"));
    assert!(!observe(&mut o,b,30000,"a",30000,"playing"));
    assert_eq!(o.summary().progress_ms,0);
}

#[test]
fn metadata_memory_is_bounded_and_repeated_labels_deduplicate() {
    let b=Instant::now();let mut o=Observer::default();
    for i in 0..300u64 {
        let title=format!("track-{i}");
        o.break_chain();
        observe(&mut o,b,i*10000,&title,0,"playing");
        assert!(observe(&mut o,b,i*10000+5000,&title,5000,"playing"));
    }
    o.break_chain();
    observe(&mut o,b,3_000_000,"track-0",0,"playing");
    assert!(observe(&mut o,b,3_005_000,"track-0",5000,"playing"));
    let s=o.summary();
    assert_eq!(s.distinct_labels,256);
    assert!(s.labels_truncated);
    assert_eq!(s.progress_ms,301*4900);
    let huge="x".repeat(2049);
    assert!(!observe(&mut o,b,3_010_000,&huge,0,"playing"));
}

#[test]
fn durable_delta_is_per_sample_and_never_uses_cumulative_fractional_carry() {
    let b=Instant::now();let mut o=Observer::default();
    let mut s=report("a",0,"playing");
    assert_eq!(o.observe_delta_ms(&s,at(b,0),at(b,100)),0);
    s.position_ticks=19_999;
    assert_eq!(o.observe_delta_ms(&s,at(b,5000),at(b,5100)),1);
    s.position_ticks=39_998;
    assert_eq!(o.observe_delta_ms(&s,at(b,10000),at(b,10100)),1);
    assert_eq!(o.summary().progress_ms,3);
    o.break_chain();s.title="b".into();
    assert_eq!(o.observe_delta_ms(&s,at(b,15000),at(b,15100)),0);
    s.position_ticks+=50_000_000;
    assert_eq!(o.observe_delta_ms(&s,at(b,20000),at(b,20100)),4900);
}
