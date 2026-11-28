#![cfg(windows)]
use akula_music::TrackKey;
use akula_music::playback::{Event, Player, Track};
use akula_music::playback::pcm::Format;
use akula_music_wasapi_lab::WasapiOutput;
use std::num::NonZeroU64;
use std::time::{Duration, Instant};

/// Explicit hardware witness. Silent PCM source + underrun silence;
/// tests endpoint consumption, not audible acoustics or real music playback.
#[test]
#[ignore = "requires an accessible Windows default audio endpoint; opt in manually"]
fn real_endpoint_consumes_source_frames_without_crediting_padding_silence() {
    let mut player = Player::new(NonZeroU64::new(1).unwrap());
    let track = Track::new(TrackKey::new("lab", "silent-witness").unwrap(), 10_000).unwrap();
    let load = player.replace(vec![track], 0).unwrap().ticket();
    let mut device = WasapiOutput::open(Format::new(48_000, 2).unwrap(), load).unwrap();
    let run = player.receive(load, Event::Ready).unwrap().unwrap().ticket();
    device.resume(run).unwrap();
    let source_frames = (device.capacity_frames() / 2).min(480);
    assert!(source_frames > 0);
    let pcm = vec![0i16; source_frames * 2];
    device.submit(run, &pcm, source_frames).unwrap();
    let deadline = Instant::now() + Duration::from_secs(3);
    while device.confirmed_audio_frames() < source_frames as u64 && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(5));
        device.poll(run).unwrap();
    }
    let pause = player.set_paused(true).unwrap().unwrap().ticket();
    device.pause(pause).unwrap();
    assert_eq!(device.confirmed_audio_frames(), source_frames as u64);
    assert!(device.poll(run).is_err());
}
