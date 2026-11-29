use super::LocalSource;
use crate::decode_worker::{DecodeWorker, SourceError, WorkerError};
use crate::decoder::MediaDecoder;
use akula_music::playback::Ticket;
use std::path::PathBuf;

impl DecodeWorker {
    pub fn spawn_local(path: PathBuf, generation: Ticket) -> Result<Self, WorkerError> {
        Self::spawn_local_at(path, generation, 0)
    }

    /// Position a fresh reader inside its own MTA, never on the output owner.
    pub fn spawn_local_at(path: PathBuf, generation: Ticket, requested_ms: u64) -> Result<Self, WorkerError> {
        Self::spawn(generation, move || {
            let decoder = MediaDecoder::open_local_at(&path, generation, requested_ms)
                .map_err(|_| SourceError::Open)?;
            Ok(LocalSource { decoder, generation })
        })
    }
}
