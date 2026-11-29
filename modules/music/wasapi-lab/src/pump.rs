//! Bounded single-owner PCM handoff. No device I/O, threads or blocking loops.
//! The sink must accept an entire packet or report failure without consuming it;
//! an ambiguous native failure requires abandoning the stream, not retrying it.
use akula_music::playback::Ticket;
use akula_music::playback::pcm::{Format, PcmBuffer, PcmError};

pub const MAX_PACKET_BYTES: usize = 64 * 1024;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum PumpError {
    Pcm(PcmError),
    Allocation,
    StaleTicket,
    InputEnded,
}

impl From<PcmError> for PumpError {
    fn from(error: PcmError) -> Self {
        Self::Pcm(error)
    }
}

#[derive(Debug, Eq, PartialEq)]
pub enum TransferError<E> {
    Pump(PumpError),
    Sink(E),
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Transfer {
    Submitted(usize),
    Blocked,
    NeedInput,
    InputDrained,
}

pub struct Pump {
    format: Format,
    ticket: Ticket,
    ring: PcmBuffer,
    packet: Vec<i16>,
    staged: usize,
    ended: bool,
}

impl Pump {
    pub fn new(format: Format, load: Ticket, buffer_ms: u32) -> Result<Self, PumpError> {
        let ring = PcmBuffer::new(format, load, buffer_ms)?;
        let frames = (format.rate() as usize).div_ceil(50)
            .min(MAX_PACKET_BYTES / (format.channels() * 2))
            .min(ring.capacity_frames());
        let samples = frames * format.channels();
        let mut packet = Vec::new();
        packet.try_reserve_exact(samples).map_err(|_| PumpError::Allocation)?;
        packet.resize(samples, 0);
        Ok(Self { format, ticket: load, ring, packet, staged: 0, ended: false })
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

    /// Host must quiesce the old producer before retagging. Preserve the staged
    /// packet, queued PCM and end-of-input across same-session pause/resume.
    pub fn retag(&mut self, ticket: Ticket) -> Result<(), PumpError> {
        self.check_transition(ticket)?;
        self.ring.retag(ticket)?;
        self.ticket = ticket;
        Ok(())
    }

    /// Host must separately quiesce/reset the device and reposition the source.
    /// No data from before a seek survives this revision.
    pub fn reset(&mut self, ticket: Ticket) -> Result<(), PumpError> {
        self.check_transition(ticket)?;
        self.ring.reset(ticket)?;
        self.ticket = ticket;
        self.staged = 0;
        self.ended = false;
        Ok(())
    }

    /// One packet at most per call. Retain the same bytes on a definite
    /// retryable sink refusal. The caller must not retry an uncertain release.
    /// InputDrained does NOT mean the device has finished playing.
    pub fn transfer<E>(&mut self, ticket: Ticket, available: usize, submit: impl FnOnce(&[i16]) -> Result<(), E>) -> Result<Transfer, TransferError<E>> {
        self.check(ticket).map_err(TransferError::Pump)?;
        if self.staged == 0 {
            let queued = self.ring.queued_frames();
            if queued == 0 {
                return Ok(if self.ended { Transfer::InputDrained } else { Transfer::NeedInput });
            }
            let frames = queued.min(available).min(self.packet_frames());
            if frames == 0 {
                return Ok(Transfer::Blocked);
            }
            let count = frames * self.format.channels();
            self.ring.pull(ticket, &mut self.packet[..count])
                .map_err(|e| TransferError::Pump(e.into()))?;
            self.staged = frames;
        }
        if available < self.staged {
            return Ok(Transfer::Blocked);
        }
        let frames = self.staged;
        let count = frames * self.format.channels();
        submit(&self.packet[..count]).map_err(TransferError::Sink)?;
        self.staged = 0;
        Ok(Transfer::Submitted(frames))
    }

    fn check(&self, ticket: Ticket) -> Result<(), PumpError> {
        if ticket != self.ticket {
            return Err(PumpError::StaleTicket);
        }
        Ok(())
    }

    fn check_transition(&self, ticket: Ticket) -> Result<(), PumpError> {
        if ticket.owner() != self.ticket.owner() || ticket.session() != self.ticket.session()
            || ticket.revision() <= self.ticket.revision()
        {
            return Err(PumpError::StaleTicket);
        }
        Ok(())
    }
}
