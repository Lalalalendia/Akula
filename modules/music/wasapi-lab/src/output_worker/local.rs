use super::{DeviceFault, OutputWorker, PlaybackError};
use crate::{WasapiOutput, decode_worker::DecodeWorker};
use akula_music::playback::Ticket;
use std::path::PathBuf;

impl OutputWorker {
    /// Non-shipping single local track; no seek or playlist admission yet.
    /// Native decoder is created on MTA, WASAPI on its own STA owner.
    pub fn spawn_local(path: PathBuf, load: Ticket) -> Result<Self, PlaybackError> {
        if load.session() == 0 || load.session() != load.revision() {
            return Err(PlaybackError::InvalidTicket);
        }
        let decoder = DecodeWorker::spawn_local(path, load)?;
        Self::spawn(load, decoder, |format, ticket| {
            WasapiOutput::open(format, ticket).map_err(|_| DeviceFault::Native)
        })
    }
}
