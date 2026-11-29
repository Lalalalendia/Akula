use super::{OutputWorker, PlaybackError};
use akula_music::playback::Ticket;
use std::path::PathBuf;
mod guarded;

impl OutputWorker {
    /// Single managed native playback session, including cleanup.
    pub fn spawn_local(path: PathBuf, load: Ticket) -> Result<Self, PlaybackError> {
        Self::spawn_local_guarded(path,load,None)
    }
}
