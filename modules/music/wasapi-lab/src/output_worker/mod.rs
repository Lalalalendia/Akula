//! A single-session playback owner. The controller supplies SetPaused tickets;
//! native output and the PCM consumer are never owned by the UI.
mod run;
mod control;
mod session;
#[cfg(windows)] mod local;

use crate::decode_worker::{DecodeWorker, WorkerError};
use crate::pump::PumpError;
use akula_music::playback::{Ticket, pcm::Format, worker::frames::FrameError};
use std::sync::{Arc, Mutex, atomic::{AtomicBool, Ordering}, mpsc::SyncSender};
use std::thread::JoinHandle;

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
    /// Quiesce, settle and reset old queued frames before changing ticket.
    fn seek_reset(&mut self, _ticket: Ticket) -> Result<(), DeviceFault> {
        Err(DeviceFault::Native)
    }
    fn submit(&mut self, ticket: Ticket, pcm: &[i16]) -> Result<(), DeviceFault>;
    /// Terminal stop/settle, never subsequently reused. Do not invent receipts.
    fn finish(&mut self, ticket: Ticket) -> Result<(), DeviceFault>;
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum PlaybackError {
    InvalidTicket,
    UnsupportedSeek,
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
    Seeking,
    /// Source positioning succeeded; requested, not measured media time.
    Seeked { requested_ms: u64 },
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
    action: Action,
}

#[derive(Clone, Copy)]
enum Action { Pause(bool), Seek(u64) }

type SeekFactory = Box<dyn FnMut(Ticket, u64) -> Result<DecodeWorker, WorkerError> + Send>;


pub struct OutputWorker {
    load: Ticket,
    seekable: bool,
    commands: SyncSender<Command>,
    stopped: Arc<AtomicBool>,
    status: Arc<Mutex<Snapshot>>,
    handle: Option<JoinHandle<()>>,
}

impl OutputWorker {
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
