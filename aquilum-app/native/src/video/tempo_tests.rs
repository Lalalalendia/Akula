use super::*;

const HZ: u32 = 8_000;

fn tone() -> Vec<i16> {
    (0..HZ * 2)
        .map(|i| (12_000.0 * (std::f64::consts::TAU * 440.0 * f64::from(i) / f64::from(HZ)).sin()) as i16)
        .collect()
}

fn drain(tempo: &mut Tempo, out: &mut Vec<i16>) {
    while let Some(block) = tempo.pull() {
        assert!(block.len() <= tempo.format.hop * tempo.format.channels);
        out.extend(block);
    }
}

fn stretch(pcm: &[i16], channels: usize, quarters: u8, chunk: usize) -> Vec<i16> {
    let mut tempo = Tempo::new(HZ, channels, quarters).unwrap();
    let mut out = Vec::new();
    for samples in pcm.chunks(chunk * channels) {
        assert!(tempo.push(samples));
        drain(&mut tempo, &mut out);
        assert!(tempo.input.len() <= tempo.format.capacity * channels);
    }
    tempo.finish();
    drain(&mut tempo, &mut out);
    assert!(tempo.pull().is_none());
    assert_eq!(out.len() / channels, pcm.len() / channels * 4 / usize::from(quarters));
    out
}

fn frequency(samples: &[i16]) -> f64 {
    let trim = HZ as usize / 10;
    let interior = &samples[trim..samples.len() - trim];
    let crossings = interior.windows(2).filter(|pair| pair[0] <= 0 && pair[1] > 0).count();
    crossings as f64 * f64::from(HZ) / (interior.len() - 1) as f64
}

#[test]
fn seven_rates_preserve_tone_pitch_and_exact_frame_count() {
    let pcm = tone();
    for quarters in 2..=8 {
        let out = stretch(&pcm, 1, quarters, 640);
        let measured = frequency(&out);
        eprintln!("VIDEO25B speed={} output={} measured_hz={measured}", f64::from(quarters) / 4.0, out.len());
        assert!((measured - 440.0).abs() <= 22.0, "pitch drift at {quarters}/4");
        assert!(out.iter().any(|&sample| sample.abs() > 5_000));
        if quarters == NORMAL {
            assert_eq!(out, pcm, "1x must be sample-exact");
        }
    }
}

#[test]
fn stereo_alignment_and_chunk_boundaries() {
    let stereo: Vec<_> = tone().into_iter().flat_map(|x| [x, -x]).collect();
    for quarters in [2, 5, 8] {
        let a = stretch(&stereo, 2, quarters, 317);
        let b = stretch(&stereo, 2, quarters, 900);
        assert_eq!(a, b, "transport chunk size changed the waveform");
        assert!(a.chunks_exact(2).all(|pair| pair[0] == -pair[1]));
    }
}

#[test]
fn silence_starvation_and_short_eof() {
    let mut tempo = Tempo::new(HZ, 1, 2).unwrap();
    assert!(tempo.push(&[0; 31]));
    assert!(tempo.pull().is_none(), "lookahead must not fabricate samples");
    tempo.finish();
    assert_eq!(tempo.pull().unwrap(), vec![0; 62]);
    assert!(tempo.pull().is_none());
    assert!(!tempo.push(&[0]));
    let pcm = [1, -2, 300, -400];
    assert_eq!(stretch(&pcm, 1, NORMAL, 2), pcm);
}

#[test]
fn invalid_pcm_and_backpressure_do_not_mutate_counters() {
    for (hz, channels, quarters) in [(0, 1, 4), (8_000, 0, 4), (8_000, 9, 4), (8_000, 2, 1), (8_000, 2, 9)] {
        assert!(Tempo::new(hz, channels, quarters).is_none());
    }
    let mut tempo = Tempo::new(HZ, 2, 6).unwrap();
    assert!(!tempo.push(&[1]));
    assert_eq!(tempo.received, 0);
    let pcm = vec![0; tempo.format.capacity * 2];
    assert!(tempo.push(&pcm));
    assert!(!tempo.push(&[0, 0]));
    assert_eq!(tempo.received, tempo.format.capacity as u64);
    assert!(tempo.pull().is_some());
    // Once enough old frames are discarded, a producer can submit more.
    for _ in 0..8 {
        let _ = tempo.pull();
    }
    assert!(tempo.push(&[0, 0]));
}

#[test]
fn reset_fences_prior_audio_and_clock_uses_played_frames() {
    let mut tempo = Tempo::new(HZ, 1, 6).unwrap();
    assert!(tempo.push(&[10; 2_000]));
    let out = tempo.pull().unwrap();
    let played = out.len() as u64 / 2;
    assert_eq!(tempo.media_frames_played(played), played * 6 / 4);
    assert_eq!(tempo.media_frames_played(u64::MAX), out.len() as u64 * 6 / 4);
    tempo.reset();
    assert_eq!(tempo.media_frames_played(played), 0);
    assert!(tempo.push(&[0; 1_000]));
    tempo.finish();
    let mut output = Vec::new();
    drain(&mut tempo, &mut output);
    assert!(output.iter().all(|&x| x == 0));
    assert_eq!(output.len(), 666);
}
