//! Bounded background owner of one private helper connection.
//! All OS launch, I/O, cancellation and reaping happen off the caller thread.
mod run;
mod wire_worker;
use super::client::{ClientError, Revision};
use crate::external::{Control, MediaStatus};
use std::{
    io::{self, Read, Write},
    sync::{Arc, atomic::{AtomicBool, AtomicU8, Ordering}, mpsc::{self, Receiver, SyncSender, TryRecvError}},
    thread::{self, JoinHandle}, time::{Duration, Instant},
};

/// Must terminate the child and unblock all three streams within a bounded time.
/// The implementation also owns the process and cleans it up on Drop.
pub trait Owner: Send + 'static {
    fn cancel(&mut self) -> io::Result<()>;
}
pub struct Transport<O, R, W, D> {
    pub owner: O,
    pub reader: R,
    pub writer: W,
    pub diagnostics: D,
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Operation {
    List,
    Select { listing: Revision, index: usize },
    Confirm { selection: Revision },
    Status { selection: Revision },
    Control { selection: Revision, command: Control },
    Clear { selection: Revision }, Mixer(crate::volume::channel::Command<Revision>),
}
#[derive(Debug, Eq, PartialEq)]
pub enum Answer {
    Listed(Revision, Vec<String>),
    Selected(Revision, MediaStatus),
    Confirmed,
    Status(MediaStatus),
    Accepted(bool),
    Cleared, Mixer(Revision,crate::volume::channel::Answer),
}
#[derive(Debug)]
pub struct Completed { pub ticket: u64, pub result: Result<Answer, ClientError> }
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Phase { Opening, Ready, Closing, Closed, TimedOut, Failed, Diagnostics, CleanupFailed }
impl Phase {
    fn decode(n: u8) -> Self {
        match n { 0 => Self::Opening, 1 => Self::Ready, 2 => Self::Closing, 3 => Self::Closed,
            4 => Self::TimedOut, 5 => Self::Failed, 6 => Self::Diagnostics, _ => Self::CleanupFailed }
    }
    fn encode(self) -> u8 { self as u8 }
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum AccessError { Busy, NotReady, Closed, Exhausted, Protocol }
struct Work { ticket: u64, operation: Operation, deadline: Instant }
enum Event { Submit(Work), Connected(bool), Done(Completed, bool), DiagnosticFault, Stop }

pub struct Supervisor {
    events: SyncSender<Event>,
    replies: Receiver<Completed>,
    phase: Arc<AtomicU8>,
    stop: Arc<AtomicBool>,
    worker: Option<JoinHandle<()>>,
    timeout: Duration,
    next: u64,
    pending: Option<u64>,
}
impl Supervisor {
    pub fn start<O, R, W, D>(
        factory: impl FnOnce() -> io::Result<Transport<O, R, W, D>> + Send + 'static,
        timeout: Duration,
    ) -> io::Result<Self>
    where O: Owner, R: Read + Send + 'static, W: Write + Send + 'static, D: Read + Send + 'static {
        if timeout.is_zero() || timeout > Duration::from_secs(60) {
            return Err(io::Error::new(io::ErrorKind::InvalidInput, "invalid music operation timeout"));
        }
        // At most one user operation, one I/O completion, one diagnostic
        // fault and one stop notification can be outstanding.
        let (events, incoming) = mpsc::sync_channel(4);
        let (replies, receive) = mpsc::sync_channel(1);
        let phase = Arc::new(AtomicU8::new(Phase::Opening.encode()));
        let stop = Arc::new(AtomicBool::new(false));
        let (sender, p, s) = (events.clone(), phase.clone(), stop.clone());
        let deadline = Instant::now() + timeout;
        let worker = thread::Builder::new().name("akula-music-supervisor".into()).spawn(move ||
            run::run(factory, incoming, sender, replies, p, s, deadline))?;
        Ok(Self { events, replies: receive, phase, stop, worker: Some(worker), timeout, next: 1, pending: None })
    }
    pub fn phase(&self) -> Phase {
        let phase = Phase::decode(self.phase.load(Ordering::Acquire));
        if self.stop.load(Ordering::Acquire) && matches!(phase, Phase::Opening | Phase::Ready) {
            Phase::Closing
        } else { phase }
    }
    pub fn submit(&mut self, operation: Operation) -> Result<u64, AccessError> {
        match self.phase() {
            Phase::Ready => {}, Phase::Opening => return Err(AccessError::NotReady),
            _ => return Err(AccessError::Closed),
        }
        if self.pending.is_some() { return Err(AccessError::Busy); }
        let ticket = self.next;
        let next = ticket.checked_add(1).ok_or(AccessError::Exhausted)?;
        self.events.try_send(Event::Submit(Work { ticket, operation, deadline: Instant::now() + self.timeout }))
            .map_err(|_| AccessError::Closed)?;
        self.pending = Some(ticket);
        self.next = next;
        Ok(ticket)
    }
    pub fn poll(&mut self) -> Result<Option<Completed>, AccessError> {
        let Some(ticket) = self.pending else { return Ok(None); };
        if self.stop.load(Ordering::Acquire) { self.pending = None; return Err(AccessError::Closed); }
        match self.replies.try_recv() {
            Ok(reply) if reply.ticket == ticket => { self.pending = None; Ok(Some(reply)) }
            Ok(_) => { self.stop(); Err(AccessError::Protocol) }
            Err(TryRecvError::Empty) if self.phase() == Phase::Ready => Ok(None),
            Err(_) => { self.pending = None; Err(AccessError::Closed) }
        }
    }
    /// Nonblocking; the supervisor owns kill/wait/joins, never the UI.
    pub fn stop(&mut self) {
        self.pending = None;
        if !self.stop.swap(true, Ordering::AcqRel) { let _ = self.events.try_send(Event::Stop); }
    }
    pub fn join_finished(&mut self) -> bool {
        if self.worker.as_ref().is_some_and(|h| !h.is_finished()) { return false; }
        if let Some(worker) = self.worker.take() {
            if worker.join().is_err() { self.phase.store(Phase::CleanupFailed.encode(), Ordering::Release); }
        }
        true
    }
}
impl Drop for Supervisor { fn drop(&mut self) { self.stop(); } }
