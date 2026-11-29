use super::{DecodeError, MediaDecoder};
use crate::pump::Pump;
use akula_music::playback::{Ticket, pcm::Format};

impl MediaDecoder {
    pub fn format(&self) -> Format {
        self.block.format()
    }

    /// Retag only a quiesced same-session producer for pause/resume.
    pub fn retag(&mut self, ticket: Ticket) -> Result<(), DecodeError> {
        if self.failed {
            return Err(DecodeError::Poisoned);
        }
        Ok(self.block.retag(ticket)?)
    }

    pub fn feed(&mut self, ticket: Ticket, pump: &mut Pump) -> Result<usize, DecodeError> {
        if self.failed {
            return Err(DecodeError::Poisoned);
        }
        Ok(self.block.feed(ticket, pump)?)
    }

    /// Consume only complete frames, without touching the native reader.
    pub fn copy_pcm(&mut self, ticket: Ticket, output: &mut [i16]) -> Result<usize, DecodeError> {
        if self.failed {
            return Err(DecodeError::Poisoned);
        }
        Ok(self.block.take_into(ticket, output)?)
    }
}
