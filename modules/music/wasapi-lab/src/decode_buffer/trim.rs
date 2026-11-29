use super::{BlockError, DecodedBlock};
use akula_music::playback::Ticket;

impl DecodedBlock {
    /// Trim a just-decoded block before a requested media timestamp (100 ns).
    /// Use integer ceil to avoid retaining an earlier frame. A timestamp
    /// rounded by the native codec may still lose a boundary frame; no claim
    /// of sample-exact seek. The timestamp describes the remaining prefix.
    pub fn discard_before(&mut self, ticket: Ticket, timestamp: i64, target: i64) -> Result<usize, BlockError> {
        self.check(ticket)?;
        if target <= timestamp { return Ok(0); }
        let delta = (i128::from(target) - i128::from(timestamp)) as u128;
        let frames = (delta * u128::from(self.format.rate())).div_ceil(10_000_000);
        let discard = frames.min(self.pending_frames() as u128) as usize;
        self.start += discard * self.format.channels();
        Ok(discard)
    }
}
