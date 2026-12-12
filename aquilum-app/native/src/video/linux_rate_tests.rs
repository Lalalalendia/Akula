use super::*;
use std::time::{Duration, Instant};

fn wait_position(engine: &mut Engine, expected: f64) {
    let deadline = Instant::now() + Duration::from_secs(8);
    loop {
        let _ = engine.frame();
        let (_, at, _, _) = engine.status();
        if (at - expected).abs() < 0.25 {
            return;
        }
        assert!(Instant::now() < deadline, "seek did not settle at {expected}, at {at}");
        std::thread::sleep(Duration::from_millis(15));
    }
}

fn measured_rate(engine: &mut Engine, speed: PlaybackRate) -> f64 {
    assert!(engine.set_rate(speed));
    engine.seek_exact(0.1);
    let (_, _, duration, _) = engine.status();
    wait_position(engine, duration * 0.1);
    engine.toggle();
    let deadline = Instant::now() + Duration::from_secs(8);
    let baseline = loop {
        let _ = engine.frame();
        let (_, position, _, _) = engine.status();
        if position > duration * 0.1 + 0.2 {
            break position;
        }
        assert!(Instant::now() < deadline, "playback did not advance");
        std::thread::sleep(Duration::from_millis(15));
    };
    let start = Instant::now();
    while start.elapsed() < Duration::from_secs(2) {
        let _ = engine.frame();
        std::thread::sleep(Duration::from_millis(15));
    }
    let (_, end, _, _) = engine.status();
    let elapsed = start.elapsed().as_secs_f64();
    engine.toggle();
    (end - baseline) / elapsed
}

#[test]
#[ignore = "requires local GStreamer scaletempo plugin, audio output and a seekable >=20-second VP8/Vorbis or compatible clip in AQ_VIDEO"]
fn rate_change_pause_and_seek_use_source_media_time() {
    let path = std::path::PathBuf::from(std::env::var_os("AQ_VIDEO").expect("AQ_VIDEO"));
    let mut engine = Engine::open_with_tempo(&path).expect("GStreamer rate-control transport");
    let (result, _, _) = engine.playbin.state(PREROLL);
    result.expect("preroll");
    assert!(engine.duration() >= 20.0);
    for speed in [PlaybackRate::Half, PlaybackRate::Normal, PlaybackRate::OneAndHalf, PlaybackRate::Double] {
        let measured = measured_rate(&mut engine, speed);
        eprintln!("VIDEO25A rate={} measured={measured}", speed.multiplier());
        assert!((measured - speed.multiplier()).abs() <= 0.25, "wrong playback rate");
        let (_, at, duration, _) = engine.status();
        assert_eq!(engine.rate, speed);
        std::thread::sleep(Duration::from_millis(250));
        assert!((engine.status().1 - at).abs() < 0.2, "paused clock advanced");
        engine.seek_exact(0.05);
        wait_position(&mut engine, duration * 0.05);
        assert_eq!(engine.rate, speed, "seek reset the speed");
    }
}
