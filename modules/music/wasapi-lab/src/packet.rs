use akula_music::playback::pcm::{Format, Pull};

pub(super) fn shape(format: Format, samples: usize, silence: usize, capacity: usize) -> Option<Pull> {
    if samples % format.channels() != 0 {
        return None;
    }
    let audio_frames = samples / format.channels();
    let total = audio_frames.checked_add(silence)?;
    if total > capacity {
        return None;
    }
    Some(Pull { audio_frames, silence_frames: silence })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stereo_counts_frames_not_samples() {
        let f = Format::new(48_000, 2).unwrap();
        assert_eq!(shape(f, 8, 2, 6), Some(Pull { audio_frames: 4, silence_frames: 2 }));
    }

    #[test]
    fn rejects_partial_frame() {
        let f = Format::new(48_000, 2).unwrap();
        assert!(shape(f, 3, 0, 8).is_none());
    }

    #[test]
    fn rejects_capacity_and_overflow() {
        let f = Format::new(48_000, 1).unwrap();
        assert!(shape(f, 8, 1, 8).is_none());
        assert!(shape(f, usize::MAX, 1, usize::MAX).is_none());
    }

    #[test]
    fn empty_and_silence_only_packets() {
        let f = Format::new(48_000, 2).unwrap();
        assert_eq!(shape(f, 0, 0, 8).unwrap().audio_frames, 0);
        assert_eq!(shape(f, 0, 8, 8).unwrap().silence_frames, 8);
    }
}
