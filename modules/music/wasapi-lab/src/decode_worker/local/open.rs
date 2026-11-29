use super::LocalSource;
use crate::decode_worker::{DecodeWorker, SourceError, WorkerError};
use crate::decoder::MediaDecoder;
use akula_music::playback::Ticket;
use std::path::PathBuf;
impl LocalSource {
    pub(crate) fn open(path: PathBuf, generation: Ticket, ms: u64) -> Result<Self, SourceError> {
        let decoder = MediaDecoder::open_local_at(&path, generation, ms).map_err(|_| SourceError::Open)?;
        Ok(Self { decoder, generation })
    }
}
impl DecodeWorker {
    pub fn spawn_local(path: PathBuf, generation: Ticket) -> Result<Self, WorkerError> {
        Self::spawn_local_at(path, generation, 0)
    }
    pub fn spawn_local_at(path: PathBuf, generation: Ticket, requested_ms: u64) -> Result<Self, WorkerError> {
        Self::spawn(generation, move || LocalSource::open(path, generation, requested_ms))
    }
}
