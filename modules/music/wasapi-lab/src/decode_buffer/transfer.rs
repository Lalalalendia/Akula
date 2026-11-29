use super::{BlockError, DecodedBlock};
use crate::pump::Pump;
use akula_music::playback::Ticket;

impl DecodedBlock {
    /// One nonblocking push. Only accepted whole frames retire from this block.
    pub fn feed(&mut self, ticket: Ticket, pump: &mut Pump) -> Result<usize, BlockError> {
        self.check(ticket)?;
        if pump.format() != self.format {
            return Err(BlockError::FormatMismatch);
        }
        let frames = pump.push(ticket, self.samples()).map_err(BlockError::Pump)?;
        self.start += frames * self.format.channels();
        Ok(frames)
    }

    /// Copy only a whole-frame prefix into a preallocated caller buffer.
    /// No source bytes are retired on invalid ticket or alignment.
    pub fn take_into(&mut self, ticket: Ticket, output: &mut [i16]) -> Result<usize, BlockError> {
        self.check(ticket)?;
        let channels = self.format.channels();
        if output.len() % channels != 0 {
            return Err(BlockError::Misaligned);
        }
        let count = output.len().min(self.end - self.start);
        output[..count].copy_from_slice(&self.samples[self.start..self.start + count]);
        self.start += count;
        Ok(count / channels)
    }
}
