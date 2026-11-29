//! Dedicated SQLite owner. Queue admission is not a durable acknowledgment.
mod run;
use crate::{FrameProgress, FrameReceipt, StoreError, StoredOutcome};
use akula_music::{TrackKey, playback::Ticket};
use std::{path::PathBuf, sync::{Arc, Mutex, mpsc::{self, SyncSender, TrySendError}}, thread::{self, JoinHandle}};

pub const WRITER_SLOTS: usize = 8;

pub struct FrameSession {
    pub account: String,
    pub id: String,
    pub track: TrackKey,
    pub duration_ms: i64,
    pub load: Ticket,
    pub sample_rate: u32,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum WriterState {
    Opening,
    Committed(FrameProgress),
    Failed,
}

#[derive(Debug)]
pub enum WriterError {
    Spawn,
    Full,
    Closed,
    Panicked,
    Store(StoreError),
}

enum Command {
    Checkpoint(FrameReceipt),
    Finish(FrameReceipt, StoredOutcome),
}

/// Send only from a trusted host observing the matching playback owner.
/// No DB I/O on the caller, no unbounded event queue.
pub struct FrameWriter {
    send: SyncSender<Command>,
    state: Arc<Mutex<WriterState>>,
    handle: Option<JoinHandle<Result<(),StoreError>>>,
    finishing: bool,
}

impl FrameWriter {
    /// Only fresh persistent IDs are admitted. Reopening an old session
    /// requires explicit host recovery, never automatic playback adoption.
    pub fn spawn(path: PathBuf, session: FrameSession) -> Result<Self, WriterError> {
        let (send, receive)=mpsc::sync_channel(WRITER_SLOTS);
        let state=Arc::new(Mutex::new(WriterState::Opening));
        let published=state.clone();
        let handle=thread::Builder::new().name("akula-music-storage".into())
            .spawn(move || {
                let result=run::write(path,session,receive,&published);
                if result.is_err() { run::publish(&published,WriterState::Failed); }
                result
            }).map_err(|_| WriterError::Spawn)?;
        Ok(Self {send,state,handle:Some(handle),finishing:false})
    }

    pub fn try_checkpoint(&self, receipt: FrameReceipt) -> Result<(), WriterError> {
        self.enqueue(Command::Checkpoint(receipt))
    }

    pub fn try_finish(&mut self, receipt: FrameReceipt, outcome: StoredOutcome) -> Result<(), WriterError> {
        self.enqueue(Command::Finish(receipt,outcome))?;
        self.finishing=true;
        Ok(())
    }

    fn enqueue(&self, command: Command) -> Result<(),WriterError> {
        if self.finishing { return Err(WriterError::Closed); }
        self.send.try_send(command).map_err(|e| match e {
            TrySendError::Full(_) => WriterError::Full,
            TrySendError::Disconnected(_) => WriterError::Closed,
        })
    }

    /// Observe only committed progress; never block waiting on SQLite.
    pub fn state(&self) -> Option<WriterState> {
        self.state.try_lock().ok().map(|s| *s)
    }

    /// Poll completion; does not join a running database thread.
    pub fn join_finished(&mut self) -> Result<bool,WriterError> {
        if self.handle.as_ref().is_some_and(|h| !h.is_finished()) { return Ok(false); }
        if let Some(h)=self.handle.take() {
            h.join().map_err(|_| WriterError::Panicked)?.map_err(WriterError::Store)?;
        }
        Ok(true)
    }
}
// Dropping the handle closes the sender; queued commits can drain, but
// no implicit outcome is written. Exclusive host recovery decides death.
