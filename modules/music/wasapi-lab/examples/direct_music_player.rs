//! Opt-in native playback witness: no external player or provider network.
#[cfg(windows)]
fn main() -> Result<(), String> {
    use akula_music::{TrackKey, playback::Track};
    use akula_music_wasapi_lab::{direct_player::DirectPlayer, output_worker::OutputPhase};
    use std::{num::NonZeroU64, path::PathBuf, thread, time::Duration};

    let mut args = std::env::args_os().skip(1);
    let path = PathBuf::from(args.next().ok_or("Usage: direct_music_player ABSOLUTE_AUDIO_PATH DURATION_MS")?);
    let duration = args.next().and_then(|v| v.into_string().ok())
        .and_then(|v| v.parse::<u64>().ok()).ok_or("Invalid duration in milliseconds")?;
    if args.next().is_some() || !path.is_absolute() { return Err("Expected one absolute audio path".into()); }
    let track = Track::new(TrackKey::new("local-witness", "one").map_err(|e| format!("{e:?}"))?, duration)
        .map_err(|e| format!("{e:?}"))?;
    let mut player = DirectPlayer::start_local(NonZeroU64::new(1).unwrap(), track, path)
        .map_err(|e| format!("{e:?}"))?;
    let mut phase = None;
    loop {
        if let Some(s) = player.poll().map_err(|e| format!("{e:?}"))? {
            if phase != Some(s.output.phase) {
                println!("{:?}", s.output.phase);
                phase = Some(s.output.phase);
            }
            if s.joined {
                println!("Confirmed output: {} ms", s.output.listened_ms);
                return match s.output.phase {
                    OutputPhase::Ended => Ok(()),
                    other => Err(format!("Playback ended with {other:?}")),
                };
            }
            if s.output.phase == OutputPhase::DeviceLost { player.stop(); }
        }
        thread::sleep(Duration::from_millis(20));
    }
}

#[cfg(not(windows))]
fn main() {
    eprintln!("Direct native witness requires Windows");
}
