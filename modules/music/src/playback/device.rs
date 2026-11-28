//! Single-owner accounting for a dedicated FIFO device stream.
//! No operating-system calls. A successful submit is not a played receipt.
use super::{pcm::{Format, Pull, MAX_BYTES}, Ticket};
use std::collections::VecDeque;

pub const MAX_RUNS: usize = 4096;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum DeviceError {
    InvalidCapacity,
    Allocation,
    InvalidTicket,
    StaleTicket,
    Held,
    Full,
    TooFragmented,
    InvalidPadding,
    CounterExhausted,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Transition {
    /// Device was quiesced, old padding settled; queued frames are retained.
    Retain,
    /// Device reset succeeded; unconfirmed frames are discarded, not credited.
    Reset,
}

#[derive(Clone, Copy)]
struct Run {
    audio: bool,
    frames: usize,
}

pub struct DeviceLedger {
    ticket: Ticket,
    capacity: usize,
    run_limit: usize,
    runs: VecDeque<Run>,
    pending: usize,
    pending_audio: usize,
    confirmed: u64,
    audible: bool,
}

impl DeviceLedger {
    pub fn new(format: Format, load: Ticket, capacity: usize) -> Result<Self, DeviceError> {
        if load.session() == 0 || load.session() != load.revision() {
            return Err(DeviceError::InvalidTicket);
        }
        let max_frames = (format.rate() as usize * 2)
            .min(MAX_BYTES / (format.channels() * 2));
        if capacity == 0 || capacity > max_frames {
            return Err(DeviceError::InvalidCapacity);
        }
        let run_limit = capacity.min(MAX_RUNS);
        let mut runs = VecDeque::new();
        runs.try_reserve_exact(run_limit).map_err(|_| DeviceError::Allocation)?;
        Ok(Self {
            ticket: load, capacity, run_limit, runs, pending: 0,
            pending_audio: 0, confirmed: 0, audible: false,
        })
    }

    pub fn pending_frames(&self) -> usize {
        self.pending
    }

    pub fn confirmed_audio_frames(&self) -> u64 {
        self.confirmed
    }

    /// The caller must stop/settle the old device before changing authorization.
    /// A new session (or owner) requires a new ledger and a quiesced old stream.
    pub fn advance(&mut self, ticket: Ticket, audible: bool, mode: Transition) -> Result<(), DeviceError> {
        if ticket.owner() != self.ticket.owner() || ticket.session() != self.ticket.session() {
            return Err(DeviceError::InvalidTicket);
        }
        if ticket.revision() <= self.ticket.revision() {
            return Err(DeviceError::StaleTicket);
        }
        if mode == Transition::Reset {
            self.runs.clear();
            self.pending = 0;
            self.pending_audio = 0;
        }
        self.ticket = ticket;
        self.audible = audible;
        Ok(())
    }

    /// Validate before submitting PCM to the device. Only commit after the
    /// native release succeeds; no intervening ledger mutation is permitted.
    /// Pull guarantees source audio prefix followed by underrun silence.
    pub fn check_submission(&self, ticket: Ticket, pull: Pull) -> Result<(), DeviceError> {
        self.check_ticket(ticket)?;
        if !self.audible {
            return Err(DeviceError::Held);
        }
        let total = pull.audio_frames.checked_add(pull.silence_frames).ok_or(DeviceError::Full)?;
        if total > self.capacity - self.pending {
            return Err(DeviceError::Full);
        }
        let mut last = self.runs.back().map(|r| r.audio);
        let mut extra = 0;
        for (audio, frames) in [(true, pull.audio_frames), (false, pull.silence_frames)] {
            if frames != 0 && last != Some(audio) {
                extra += 1;
                last = Some(audio);
            }
        }
        if extra > self.run_limit - self.runs.len() {
            return Err(DeviceError::TooFragmented);
        }
        self.confirmed.checked_add(self.pending_audio as u64)
            .and_then(|n| n.checked_add(pull.audio_frames as u64))
            .ok_or(DeviceError::CounterExhausted)?;
        Ok(())
    }

    pub fn record_submission(&mut self, ticket: Ticket, pull: Pull) -> Result<(), DeviceError> {
        self.check_submission(ticket, pull)?;
        self.append(true, pull.audio_frames);
        self.append(false, pull.silence_frames);
        self.pending += pull.audio_frames + pull.silence_frames;
        self.pending_audio += pull.audio_frames;
        Ok(())
    }

    /// Only call with a successful, ordered device padding observation,
    /// on the same exclusive stream and without reset/foreign submissions.
    /// Returns newly confirmed source-audio frames, excluding underrun silence.
    /// A failed query must not be converted to zero padding.
    pub fn observe_padding(&mut self, ticket: Ticket, padding: usize) -> Result<u64, DeviceError> {
        self.check_ticket(ticket)?;
        if padding > self.pending {
            return Err(DeviceError::InvalidPadding);
        }
        let mut remaining = self.pending - padding;
        if remaining != 0 && !self.audible {
            return Err(DeviceError::Held);
        }
        let mut audio = 0usize;
        while remaining != 0 {
            let front = self.runs.front_mut().expect("pending frames have a run");
            let consumed = remaining.min(front.frames);
            if front.audio {
                audio += consumed;
            }
            front.frames -= consumed;
            remaining -= consumed;
            if front.frames == 0 {
                self.runs.pop_front();
            }
        }
        self.pending = padding;
        self.pending_audio -= audio;
        self.confirmed += audio as u64;
        Ok(audio as u64)
    }

    fn check_ticket(&self, ticket: Ticket) -> Result<(), DeviceError> {
        if self.ticket != ticket {
            return Err(DeviceError::StaleTicket);
        }
        Ok(())
    }

    fn append(&mut self, audio: bool, frames: usize) {
        if frames == 0 {
            return;
        }
        if let Some(last) = self.runs.back_mut() {
            if last.audio == audio {
                last.frames += frames;
                return;
            }
        }
        self.runs.push_back(Run { audio, frames });
    }
}
