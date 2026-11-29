//! Bounded decoded PCM16 block. A producer retains the unaccepted suffix.
//! No OS objects cross the producer/consumer boundary.
use crate::pump::{Pump, PumpError};
use akula_music::playback::{Ticket, pcm::Format};

pub const MAX_DECODE_BYTES: usize = 256 * 1024;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum BlockError {
    Allocation,
    InvalidTicket,
    StaleTicket,
    Busy,
    Oversize,
    Misaligned,
    FormatMismatch,
    Pump(PumpError),
}

pub struct DecodedBlock {
    format: Format,
    ticket: Ticket,
    samples: Vec<i16>,
    start: usize,
    end: usize,
}

impl DecodedBlock {
    pub fn new(format: Format, ticket: Ticket) -> Result<Self, BlockError> {
        if ticket.session() == 0 {
            return Err(BlockError::InvalidTicket);
        }
        let capacity = MAX_DECODE_BYTES / (format.channels() * 2) * format.channels();
        let mut samples = Vec::new();
        samples.try_reserve_exact(capacity).map_err(|_| BlockError::Allocation)?;
        samples.resize(capacity, 0);
        Ok(Self { format, ticket, samples, start: 0, end: 0 })
    }

    pub fn format(&self) -> Format {
        self.format
    }

    pub fn pending_frames(&self) -> usize {
        (self.end - self.start) / self.format.channels()
    }

    pub fn samples(&self) -> &[i16] {
        &self.samples[self.start..self.end]
    }

    pub fn check(&self, ticket: Ticket) -> Result<(), BlockError> {
        if ticket != self.ticket {
            return Err(BlockError::StaleTicket);
        }
        Ok(())
    }

    /// Reject malformed or oversized blocks without modifying pending audio.
    /// Convert explicitly from LE bytes; no alignment assumption on native data.
    pub fn load_bytes(&mut self, ticket: Ticket, bytes: &[u8]) -> Result<(), BlockError> {
        self.check(ticket)?;
        if self.pending_frames() != 0 {
            return Err(BlockError::Busy);
        }
        if bytes.len() > self.samples.len() * 2 {
            return Err(BlockError::Oversize);
        }
        if bytes.len() % (self.format.channels() * 2) != 0 {
            return Err(BlockError::Misaligned);
        }
        let count = bytes.len() / 2;
        for (dst, src) in self.samples[..count].iter_mut().zip(bytes.chunks_exact(2)) {
            *dst = i16::from_le_bytes([src[0], src[1]]);
        }
        self.start = 0;
        self.end = count;
        Ok(())
    }

    /// Same-session pause/resume only, after old producer is quiesced.
    /// Seeking must recreate or reset the source; never retag pre-seek audio.
    pub fn retag(&mut self, ticket: Ticket) -> Result<(), BlockError> {
        if ticket.owner() != self.ticket.owner() || ticket.session() != self.ticket.session()
            || ticket.revision() <= self.ticket.revision()
        {
            return Err(BlockError::StaleTicket);
        }
        self.ticket = ticket;
        Ok(())
    }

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
}
