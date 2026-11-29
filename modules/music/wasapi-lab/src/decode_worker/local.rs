use super::{DecodeWorker, Source, SourceError, SourceRead, WorkerError};
use crate::decoder::{DecodeStep, MediaDecoder};
use akula_music::playback::{Ticket, pcm::Format};
use std::path::PathBuf;

struct LocalSource {
    decoder: MediaDecoder,
    generation: Ticket,
}

impl Source for LocalSource {
    fn format(&self) -> Format {
        self.decoder.format()
    }

    fn read(&mut self, output: &mut [i16]) -> Result<SourceRead, SourceError> {
        match self.decoder.read_next(self.generation).map_err(|_| SourceError::Decode)? {
            DecodeStep::Pending(_) => {
                let frames = self.decoder.copy_pcm(self.generation, output)
                    .map_err(|_| SourceError::Decode)?;
                Ok(SourceRead::Frames(frames))
            }
            DecodeStep::NoProgress => Ok(SourceRead::NoProgress),
            DecodeStep::End => Ok(SourceRead::End),
        }
    }
}

impl DecodeWorker {
    /// Construct Media Foundation and its MTA on the newly created owner.
    /// This initial local source begins at zero; source seek is a follow-up.
    pub fn spawn_local(path: PathBuf, generation: Ticket) -> Result<Self, WorkerError> {
        Self::spawn(generation, move || {
            let decoder = MediaDecoder::open_local(&path, generation)
                .map_err(|_| SourceError::Open)?;
            Ok(LocalSource { decoder, generation })
        })
    }
}
