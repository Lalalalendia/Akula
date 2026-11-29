use super::super::{OutputWorker, PlaybackError, SessionAdmission};
use crate::{WasapiOutput, decode_worker::local::LocalSource, output::fault::classify};
use akula_music::playback::Ticket;
use std::{path::PathBuf, sync::Arc};

impl OutputWorker {
    /// Retain a caller's ownership guard until audio resources are disposed.
    pub fn spawn_local_guarded(path: PathBuf, load: Ticket, guard: Option<Arc<dyn Send + Sync>>) -> Result<Self, PlaybackError> {
        let initial = path.clone();
        SessionAdmission::global().spawn_recoverable_guarded(load,guard,
            move || LocalSource::open(initial, load, 0),
            |f, t| WasapiOutput::open(f, t).map_err(classify),
            |f, t| WasapiOutput::open(f, t).map_err(classify),
            move |ticket, ms| LocalSource::open(path.clone(), ticket, ms))
    }
}

