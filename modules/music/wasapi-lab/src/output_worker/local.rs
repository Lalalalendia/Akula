use super::{OutputWorker, PlaybackError};
use crate::{WasapiOutput, decode_worker::DecodeWorker};
use crate::output::fault::classify;
use akula_music::playback::Ticket;
use std::path::PathBuf;
impl OutputWorker {
    pub fn spawn_local(path: PathBuf, load: Ticket) -> Result<Self, PlaybackError> {
        if load.session() == 0 || load.session() != load.revision() {
            return Err(PlaybackError::InvalidTicket);
        }
        let decoder = DecodeWorker::spawn_local(path.clone(), load)?;
        Self::spawn_recoverable(load, decoder,
            |f, t| WasapiOutput::open(f, t).map_err(classify), |f, t| WasapiOutput::open(f, t).map_err(classify),
            move |ticket, ms| DecodeWorker::spawn_local_at(path.clone(), ticket, ms))
    }
}
