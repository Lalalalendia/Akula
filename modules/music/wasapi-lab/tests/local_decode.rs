#![cfg(windows)]
use akula_music::TrackKey;
use akula_music::playback::{Player, Track};
use akula_music_wasapi_lab::decoder::{DecodeStep, MediaDecoder};
use akula_music_wasapi_lab::pump::{Pump, Transfer};
use std::io::Write;
use std::num::NonZeroU64;
use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};

struct Fixture(PathBuf);
impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

fn wave(samples: &[i16]) -> Fixture {
    let nonce = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos();
    let path = std::env::temp_dir().join(format!("akula-music-{}-{nonce}.wav", std::process::id()));
    let mut file = std::fs::OpenOptions::new().write(true).create_new(true).open(&path).unwrap();
    let size = (samples.len() * 2) as u32;
    let mut header = Vec::new();
    header.extend(b"RIFF");
    header.extend((36 + size).to_le_bytes());
    header.extend(b"WAVEfmt ");
    header.extend(16u32.to_le_bytes());
    header.extend(1u16.to_le_bytes());
    header.extend(1u16.to_le_bytes());
    header.extend(48_000u32.to_le_bytes());
    header.extend(96_000u32.to_le_bytes());
    header.extend(2u16.to_le_bytes());
    header.extend(16u16.to_le_bytes());
    header.extend(b"data");
    header.extend(size.to_le_bytes());
    file.write_all(&header).unwrap();
    for x in samples {
        file.write_all(&x.to_le_bytes()).unwrap();
    }
    Fixture(path)
}

#[test]
fn native_wav_decoder_feeds_exact_pcm_without_endpoint() {
    let expected: Vec<i16> = (0..4_800).map(|i| (i * 13 - 20_000) as i16).collect();
    let fixture = wave(&expected);
    let mut p = Player::new(NonZeroU64::new(1).unwrap());
    let track = Track::new(TrackKey::new("lab", "wav").unwrap(), 100).unwrap();
    let t = p.replace(vec![track], 0).unwrap().ticket();
    let mut decoder = MediaDecoder::open_local(&fixture.0, t).unwrap();
    assert_eq!(decoder.format().rate(), 48_000);
    assert_eq!(decoder.format().channels(), 1);
    let mut pump = Pump::new(decoder.format(), t, 1).unwrap();
    let mut actual = Vec::new();
    let mut ended = false;
    for _ in 0..2_000 {
        match decoder.read_next(t).unwrap() {
            DecodeStep::Pending(_) => { decoder.feed(t, &mut pump).unwrap(); }
            DecodeStep::NoProgress => {}
            DecodeStep::End => { pump.end_input(t).unwrap(); }
        }
        let transfer = pump.transfer(t, usize::MAX, |pcm| {
            actual.extend_from_slice(pcm);
            Ok::<_, ()>(())
        }).unwrap();
        if transfer == Transfer::InputDrained {
            ended = true;
            break;
        }
    }
    assert!(ended);
    assert_eq!(actual, expected);
}

#[test]
#[ignore = "requires an accessible Windows default audio endpoint; opt in manually"]
fn local_wav_through_both_native_owners_has_exact_confirmed_frames() {
    use akula_music::playback::Event;
    use akula_music_wasapi_lab::output_worker::{OutputPhase, OutputWorker};
    use std::{thread, time::{Duration, Instant}};
    let fixture = wave(&[0; 4_800]);
    let mut p = Player::new(NonZeroU64::new(1).unwrap());
    let track = Track::new(TrackKey::new("lab", "native-pipeline").unwrap(), 100).unwrap();
    let load = p.replace(vec![track], 0).unwrap().ticket();
    let mut worker = OutputWorker::spawn_local(fixture.0.clone(), load).unwrap();
    let deadline = Instant::now() + Duration::from_secs(8);
    let mut commanded = false;
    loop {
        if let Some(s) = worker.snapshot() {
            match s.phase {
                OutputPhase::Ready if !commanded => {
                    let t = p.receive(load, Event::Ready).unwrap().unwrap().ticket();
                    worker.set_paused(t, false).unwrap();
                    commanded = true;
                }
                OutputPhase::Ended if s.cleaned => {
                    assert_eq!(s.confirmed_frames, 4_800);
                    assert_eq!(s.listened_ms, 100);
                    break;
                }
                OutputPhase::Failed(e) => panic!("native pipeline failed: {e:?}"),
                _ => {}
            }
        }
        assert!(Instant::now() < deadline, "native pipeline timed out");
        thread::sleep(Duration::from_millis(5));
    }
    while !worker.join_finished().unwrap() {
        assert!(Instant::now() < deadline);
        thread::sleep(Duration::from_millis(1));
    }
}

#[test]
fn native_pcm_wav_seek_discards_prefix_without_endpoint() {
    use akula_music::playback::Event;
    let expected: Vec<i16> = (0..4_800).map(|i| i as i16).collect();
    let fixture = wave(&expected);
    let mut p = Player::new(NonZeroU64::new(1).unwrap());
    let track = Track::new(TrackKey::new("lab","seek-wav").unwrap(),100).unwrap();
    let load = p.replace(vec![track],0).unwrap().ticket();
    p.receive(load,Event::Ready).unwrap();
    let seek = p.seek(50).unwrap().ticket();
    let mut decoder = MediaDecoder::open_local_at(&fixture.0,seek,50).unwrap();
    let mut actual = Vec::new();
    let mut out = [0i16;128];
    let mut ended = false;
    for _ in 0..500 {
        match decoder.read_next(seek).unwrap() {
            DecodeStep::Pending(_) => {
                let n=decoder.copy_pcm(seek,&mut out).unwrap();
                actual.extend_from_slice(&out[..n]);
            }
            DecodeStep::NoProgress => {}
            DecodeStep::End => { ended=true; break; }
        }
    }
    assert!(ended);
    assert_eq!(actual,expected[2_400..]);
}
