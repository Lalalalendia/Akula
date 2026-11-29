//! A single-session playback owner. The controller supplies SetPaused tickets;
//! native output and the PCM consumer are never owned by the UI.
mod run;
mod session;
#[cfg(windows)] mod local;

use crate::decode_worker::{DecodeWorker, WorkerError};
use crate::pump::PumpError;
use akula_music::playback::{Ticket, pcm::Format, worker::frames::FrameError};
use std::sync::{Arc, Mutex, atomic::{AtomicBool, Ordering}, mpsc::{self, SyncSender, TrySendError}};
use std::thread::{self, JoinHandle};

pub const COMMAND_SLOTS: usize = 8;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum DeviceFault {
    Backpressure,
    Native,
}

/// Device contract: dedicated FIFO, stop settles the final old-ticket receipt.
/// A retryable submit must not have accepted any bytes.
pub trait Device {
    fn capacity(&self) -> usize;
    fn available(&mut self, ticket: Ticket) -> Result<usize, DeviceFault>;
    fn confirmed(&self) -> u64;
    fn prepare(&mut self, ticket: Ticket) -> Result<(), DeviceFault>;
    fn start(&mut self, ticket: Ticket) -> Result<(), DeviceFault>;
    fn pause(&mut self, ticket: Ticket) -> Result<(), DeviceFault>;
    fn submit(&mut self, ticket: Ticket, pcm: &[i16]) -> Result<(), DeviceFault>;
    /// Terminal stop/settle, never subsequently reused. Do not invent receipts.
    fn finish(&mut self, ticket: Ticket) -> Result<(), DeviceFault>;
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum PlaybackError {
    InvalidTicket,
    Spawn,
    Full,
    Stopped,
    Panicked,
    Protocol,
    Device(DeviceFault),
    Decode(WorkerError),
    Pump(PumpError),
    Clock(FrameError),
}

impl From<WorkerError> for PlaybackError {
    fn from(e: WorkerError) -> Self { Self::Decode(e) }
}
impl From<PumpError> for PlaybackError {
    fn from(e: PumpError) -> Self { Self::Pump(e) }
}
impl From<FrameError> for PlaybackError {
    fn from(e: FrameError) -> Self { Self::Clock(e) }
}
impl From<DeviceFault> for PlaybackError {
    fn from(e: DeviceFault) -> Self { Self::Device(e) }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum OutputPhase {
    Loading,
    Ready,
    Priming,
    Playing,
    Paused,
    Ended,
    Stopped,
    Failed(PlaybackError),
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Snapshot {
    pub ticket: Ticket,
    pub phase: OutputPhase,
    pub sample_rate: Option<u32>,
    pub confirmed_frames: u64,
    pub listened_ms: u64,
    /// True only after decoder join and device disposal (not merely stopped).
    pub cleaned: bool,
}

impl Snapshot {
    fn loading(ticket: Ticket) -> Self {
        Self { ticket, phase: OutputPhase::Loading, sample_rate: None,
            confirmed_frames: 0, listened_ms: 0, cleaned: false }
    }
}

#[derive(Clone, Copy)]
struct Command {
    ticket: Ticket,
    paused: bool,
}

pub struct OutputWorker {
    load: Ticket,
    commands: SyncSender<Command>,
    stopped: Arc<AtomicBool>,
    status: Arc<Mutex<Snapshot>>,
    handle: Option<JoinHandle<()>>,
}

impl OutputWorker {
    /// Factory is called on the output owner; Device itself may be !Send.
    /// Caller supplies a fresh load ticket and a matching decoder worker.
    pub fn spawn<D: Device + 'static>(
        load: Ticket, decoder: DecodeWorker,
        open: impl FnOnce(Format, Ticket) -> Result<D, DeviceFault> + Send + 'static,
    ) -> Result<Self, PlaybackError> {
        if load.session() == 0 || load.session() != load.revision() {
            return Err(PlaybackError::InvalidTicket);
        }
        let (commands, receive) = mpsc::sync_channel(COMMAND_SLOTS);
        let stopped = Arc::new(AtomicBool::new(false));
        let status = Arc::new(Mutex::new(Snapshot::loading(load)));
        let (stop, published) = (stopped.clone(), status.clone());
        let handle = thread::Builder::new().name("akula-music-output".into())
            .spawn(move || run::run(load, decoder, open, receive, stop, published))
            .map_err(|_| PlaybackError::Spawn)?;
        Ok(Self { load, commands, stopped, status, handle: Some(handle) })
    }

    /// Queue the exact SetPaused ticket from the reducer. Call after Ready.
    /// Success means queued, not applied; observe the snapshot for acknowledgement.
    pub fn set_paused(&self, ticket: Ticket, paused: bool) -> Result<(), PlaybackError> {
        if self.stopped.load(Ordering::Acquire) {
            return Err(PlaybackError::Stopped);
        }
        if ticket.owner() != self.load.owner() || ticket.session() != self.load.session()
            || ticket.revision() <= self.load.revision()
        {
            return Err(PlaybackError::InvalidTicket);
        }
        self.commands.try_send(Command { ticket, paused }).map_err(|e| match e {
            TrySendError::Full(_) => PlaybackError::Full,
            TrySendError::Disconnected(_) => PlaybackError::Stopped,
        })?;
        self.wake();
        Ok(())
    }

    /// Copy the latest complete state without blocking the caller.
    pub fn snapshot(&self) -> Option<Snapshot> {
        self.status.try_lock().ok().map(|s| *s)
    }

    /// Stop is independent of the command queue, and never waits on native I/O.
    pub fn stop(&self) {
        self.stopped.store(true, Ordering::Release);
        self.wake();
    }

    /// A replacement session must wait until cleanup succeeds. Never join a
    /// thread still inside a synchronous native call from the UI.
    pub fn join_finished(&mut self) -> Result<bool, PlaybackError> {
        if self.handle.as_ref().is_some_and(|h| !h.is_finished()) {
            return Ok(false);
        }
        if let Some(h) = self.handle.take() {
            h.join().map_err(|_| PlaybackError::Panicked)?;
        }
        Ok(true)
    }

    fn wake(&self) {
        if let Some(h) = &self.handle { h.thread().unpark(); }
    }
}

impl Drop for OutputWorker {
    fn drop(&mut self) {
        // Nonblocking drop, not proof of completed native cleanup.
        self.stop();
    }
}
