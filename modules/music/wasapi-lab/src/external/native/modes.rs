//! Extended native modes. All requests stay on the selected WinRT object.
use super::{Probe,Result,ProbeError};
use crate::external::modes::{ModeRequest,PlaybackModes,RepeatMode};
use windows::Media::{MediaPlaybackAutoRepeatMode as NativeRepeat,Control::GlobalSystemMediaTransportControlsSessionPlaybackInfo as Info};

fn repeat(value:NativeRepeat)->Option<RepeatMode> {
    match value {
        NativeRepeat::None=>Some(RepeatMode::Off),
        NativeRepeat::Track=>Some(RepeatMode::Track),
        NativeRepeat::List=>Some(RepeatMode::List),
        _=>None,
    }
}
fn native_repeat(value:RepeatMode)->NativeRepeat {
    match value {
        RepeatMode::Off=>NativeRepeat::None,
        RepeatMode::Track=>NativeRepeat::Track,
        RepeatMode::List=>NativeRepeat::List,
    }
}
pub(super) fn snapshot(info:&Info)->Result<PlaybackModes> {
    let controls=info.Controls()?;
    Ok(PlaybackModes {
        shuffle:info.IsShuffleActive().and_then(|value|value.Value()).ok(),
        repeat:info.AutoRepeatMode().and_then(|value|value.Value()).ok().and_then(repeat),
        can_shuffle:controls.IsShuffleEnabled().unwrap_or(false),
        can_repeat:controls.IsRepeatEnabled().unwrap_or(false),
    })
}
impl Probe {
    pub fn playback_modes(&self)->Result<PlaybackModes> {
        snapshot(&self.current()?.GetPlaybackInfo()?)
    }

    /// One absolute state request. Acceptance is not evidence that the player
    /// actually changed state. The caller must read a new snapshot; never retry.
    pub fn request_mode(&self,request:ModeRequest)->Result<bool> {
        let session=self.current()?;
        if !snapshot(&session.GetPlaybackInfo()?)?.permits(request){return Err(ProbeError::Unsupported.into());}
        let result=match request {
            ModeRequest::Shuffle(enabled)=>session.TryChangeShuffleActiveAsync(enabled)?,
            ModeRequest::Repeat(mode)=>session.TryChangeAutoRepeatModeAsync(native_repeat(mode))?,
        };
        Ok(result.join()?)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn native_repeat_values_map_without_fabricated_default() {
        for mode in [RepeatMode::Off,RepeatMode::Track,RepeatMode::List] {
            assert_eq!(repeat(native_repeat(mode)),Some(mode));
        }
        assert_eq!(repeat(NativeRepeat(99)),None);
    }
}
