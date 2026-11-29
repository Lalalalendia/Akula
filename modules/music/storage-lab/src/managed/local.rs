use super::{HistoryOwner,HistoryError};
use crate::tracking::TrackedOutput;
use akula_music::playback::{Player,Track};
use akula_music_wasapi_lab::output_worker::OutputWorker;
use std::path::PathBuf;

impl HistoryOwner {
    /// Single-use guarded native playback. No DB work on the audio owner.
    pub fn start_local(self,account:String,track:Track,audio:PathBuf)
        ->Result<(Player,TrackedOutput),HistoryError>
    {
        let (player,session)=self.prepare(account,track)?;
        let output=OutputWorker::spawn_local_guarded(audio,session.load,Some(self.lease.clone()))
            .map_err(HistoryError::Output)?;
        let tracked=TrackedOutput::bind_managed(output,self.lease,session).map_err(HistoryError::Tracking)?;
        Ok((player,tracked))
    }
}
