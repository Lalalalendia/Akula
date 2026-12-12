/// Discrete playback rates shared by platform-specific transports.
/// Original-media timestamps (including captions) are never rescaled.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) enum PlaybackRate {
    Half,
    ThreeQuarters,
    #[default]
    Normal,
    OneAndQuarter,
    OneAndHalf,
    OneAndThreeQuarters,
    Double,
}

impl PlaybackRate {
    pub(super) const fn multiplier(self) -> f64 {
        match self {
            Self::Half => 0.5,
            Self::ThreeQuarters => 0.75,
            Self::Normal => 1.0,
            Self::OneAndQuarter => 1.25,
            Self::OneAndHalf => 1.5,
            Self::OneAndThreeQuarters => 1.75,
            Self::Double => 2.0,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::PlaybackRate::*;

    #[test]
    fn supported_rates_are_exact_finite_positive_multipliers() {
        let values = [Half, ThreeQuarters, Normal, OneAndQuarter, OneAndHalf, OneAndThreeQuarters, Double];
        assert_eq!(values.map(|rate| rate.multiplier()), [0.5, 0.75, 1.0, 1.25, 1.5, 1.75, 2.0]);
        assert_eq!(super::PlaybackRate::default(), Normal);
    }
}
