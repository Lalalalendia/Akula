use super::{Source, SourceError, SourceRead};
mod open;
use crate::decoder::{DecodeStep, MediaDecoder};
use akula_music::playback::{Ticket, pcm::Format};

pub(crate) struct LocalSource {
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
