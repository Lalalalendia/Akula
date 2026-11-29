use super::{OutputWorker, PlaybackError, SessionAdmission};
use crate::{WasapiOutput, decode_worker::local::LocalSource, output::fault::classify};
use akula_music::playback::Ticket;
use std::path::PathBuf;
impl OutputWorker {
    /// Single managed native playback session, including cleanup.
    pub fn spawn_local(path: PathBuf, load: Ticket) -> Result<Self, PlaybackError> {
        let initial = path.clone();
        SessionAdmission::global().spawn_recoverable(load,
            move || LocalSource::open(initial, load, 0),
            |f, t| WasapiOutput::open(f, t).map_err(classify),
            |f, t| WasapiOutput::open(f, t).map_err(classify),
            move |ticket, ms| LocalSource::open(path.clone(), ticket, ms))
    }
}
