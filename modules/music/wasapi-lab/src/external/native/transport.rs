use super::{Probe,Result,ProbeError,capabilities};
use crate::external::{Control,seek_ticks};

impl Probe {
    /// True means accepted by the external session, not that playback or a
    /// particular track was observed. Never retry a rejected command blindly.
    pub fn request(&self,command:Control)->Result<bool> {
        if let Control::Mode(mode)=command {return self.request_mode(mode);}
        let s=self.current()?;
        if !capabilities(s)?.permits(command) {return Err(ProbeError::Unsupported.into());}
        let op=match command {
            Control::Play=>s.TryPlayAsync()?,Control::Pause=>s.TryPauseAsync()?,
            Control::Next=>s.TrySkipNextAsync()?,Control::Previous=>s.TrySkipPreviousAsync()?,
            Control::Mode(_)=>unreachable!("handled above"),
            Control::SeekMs(ms)=>{
                let t=s.GetTimelineProperties()?;
                let ticks=seek_ticks(ms,t.MinSeekTime()?.Duration,t.MaxSeekTime()?.Duration)?;
                s.TryChangePlaybackPositionAsync(ticks)?
            }
        };
        Ok(op.join()?)
    }
}
