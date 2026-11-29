use super::{Pump, PumpError};
use akula_music::playback::{Ticket, pcm::Format};

impl Pump {
    pub fn format(&self) -> Format {
        self.format
    }

    pub fn packet_frames(&self) -> usize {
        self.packet.len() / self.format.channels()
    }

    pub fn queued_frames(&self) -> usize {
        self.staged + self.ring.queued_frames()
    }

    pub fn push(&mut self, ticket: Ticket, pcm: &[i16]) -> Result<usize, PumpError> {
        self.check(ticket)?;
        if self.ended {
            return Err(PumpError::InputEnded);
        }
        Ok(self.ring.push(ticket, pcm)?)
    }

    pub fn end_input(&mut self, ticket: Ticket) -> Result<(), PumpError> {
        self.check(ticket)?;
        self.ended = true;
        Ok(())
    }
}
