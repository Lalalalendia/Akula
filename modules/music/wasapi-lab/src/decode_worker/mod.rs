//! Bounded decoder owner; no native objects or blocking reads on the consumer.
mod producer;
mod consumer;
#[cfg(windows)] mod local;

use akula_music::playback::{Ticket, pcm::Format};
use crate::pump::{MAX_PACKET_BYTES, PumpError};
use std::sync::{Arc, atomic::{AtomicBool, Ordering}, mpsc::{self, Receiver, SyncSender}};
use std::thread::{self, JoinHandle};

pub const PACKET_SLOTS: usize = 4;
pub const MAX_QUEUE_PCM_BYTES: usize = PACKET_SLOTS * MAX_PACKET_BYTES;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum SourceError {
    Open,
    Decode,
    Protocol,
    NoProgress,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum SourceRead {
    Frames(usize),
    NoProgress,
    End,
}

/// Factory runs on the decoder owner; Source itself need not be Send.
/// Return actual whole frames written, not interleaved samples.
pub trait Source {
    fn format(&self) -> Format;
    fn read(&mut self, output: &mut [i16]) -> Result<SourceRead, SourceError>;
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum WorkerError {
    Allocation,
    Spawn,
    InvalidTicket,
    StaleTicket,
    NotReady,
    FormatMismatch,
    Stopped,
    Disconnected,
    Protocol,
    Panicked,
    Source(SourceError),
    Pump(PumpError),
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Feed {
    Waiting,
    Blocked,
    Accepted(usize),
    End,
}

struct Packet {
    samples: Vec<i16>,
    start: usize,
    end: usize,
}

enum Message {
    Ready(Format),
    Packet(Packet),
    End,
    Failed(SourceError),
}

#[derive(Default)]
struct Control {
    cancel: AtomicBool,
    paused: AtomicBool,
}

/// Consumer owner; at most PACKET_SLOTS shared packet allocations, including
/// those in flight, held by the consumer, or recycled. No blocking on read.
pub struct DecodeWorker {
    ticket: Ticket,
    format: Option<Format>,
    incoming: Receiver<Message>,
    recycle: SyncSender<Vec<i16>>,
    pending: Option<Packet>,
    terminal: Option<Result<(), WorkerError>>,
    control: Arc<Control>,
    handle: Option<JoinHandle<()>>,
}

impl DecodeWorker {
    pub fn spawn<S: Source + 'static>(
        ticket: Ticket, factory: impl FnOnce() -> Result<S, SourceError> + Send + 'static,
    ) -> Result<Self, WorkerError> {
        if ticket.session() == 0 {
            return Err(WorkerError::InvalidTicket);
        }
        let (recycle, free) = mpsc::sync_channel(PACKET_SLOTS);
        let (outgoing, incoming) = mpsc::sync_channel(PACKET_SLOTS + 2);
        // Preallocate only once; ownership moves, never duplicates.
        for _ in 0..PACKET_SLOTS {
            let count = MAX_PACKET_BYTES / 2;
            let mut samples = Vec::new();
            samples.try_reserve_exact(count).map_err(|_| WorkerError::Allocation)?;
            samples.resize(count, 0);
            recycle.try_send(samples).map_err(|_| WorkerError::Protocol)?;
        }
        let control = Arc::new(Control::default());
        let owned_control = Arc::clone(&control);
        let handle = thread::Builder::new().name("akula-music-decode".into())
            .spawn(move || producer::run(factory, owned_control, free, outgoing))
            .map_err(|_| WorkerError::Spawn)?;
        Ok(Self {
            ticket, format: None, incoming, recycle, pending: None,
            terminal: None, control, handle: Some(handle),
        })
    }

    /// Retag only continuous same-session audio, e.g. Ready, pause/resume.
    /// Source generation stays fixed: queued data remains valid. A seek MUST
    /// cancel this worker and create a fresh positioned source/channel.
    pub fn retag(&mut self, ticket: Ticket) -> Result<(), WorkerError> {
        self.check(self.ticket)?;
        if ticket.owner() != self.ticket.owner() || ticket.session() != self.ticket.session()
            || ticket.revision() <= self.ticket.revision()
        {
            return Err(WorkerError::StaleTicket);
        }
        self.ticket = ticket;
        Ok(())
    }

    /// Cooperative pause of further source reads, not a device pause.
    /// One in-flight read may complete; its packet remains bounded.
    pub fn set_paused(&self, ticket: Ticket, paused: bool) -> Result<(), WorkerError> {
        self.check(ticket)?;
        self.control.paused.store(paused, Ordering::Release);
        self.wake();
        Ok(())
    }

    /// Immediately fence consumer operations; never join on the caller.
    pub fn cancel(&self) {
        self.control.cancel.store(true, Ordering::Release);
        self.wake();
    }

    /// Join only after completion, so a blocked native call cannot hold the UI.
    /// The host must not start a replacement worker until this returns true.
    pub fn join_finished(&mut self) -> Result<bool, WorkerError> {
        if self.handle.as_ref().is_some_and(|h| !h.is_finished()) {
            return Ok(false);
        }
        if let Some(h) = self.handle.take() {
            h.join().map_err(|_| WorkerError::Panicked)?;
        }
        Ok(true)
    }

    fn wake(&self) {
        if let Some(h) = &self.handle {
            h.thread().unpark();
        }
    }

    fn check(&self, ticket: Ticket) -> Result<(), WorkerError> {
        if self.control.cancel.load(Ordering::Acquire) {
            return Err(WorkerError::Stopped);
        }
        if ticket != self.ticket {
            return Err(WorkerError::StaleTicket);
        }
        Ok(())
    }
}

impl Drop for DecodeWorker {
    fn drop(&mut self) {
        // Detach if a native read is still in flight; no blocking destructor.
        // Orderly hosts cancel + join_finished before dropping.
        self.cancel();
    }
}
