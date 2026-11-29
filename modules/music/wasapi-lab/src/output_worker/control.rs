use super::{Action, Command, DecodeWorker, Device, DeviceFault, Format, OutputWorker,
    PlaybackError, SeekFactory, Snapshot, Ticket, WorkerError, COMMAND_SLOTS, run};
use std::sync::{Arc, Mutex, atomic::{AtomicBool, Ordering}, mpsc::{self, TrySendError}};
use std::thread;

impl OutputWorker {
    /// Factory is called on the output owner; Device itself may be !Send.
    pub fn spawn<D: Device + 'static>(
        load: Ticket, decoder: DecodeWorker,
        open: impl FnOnce(Format, Ticket) -> Result<D, DeviceFault> + Send + 'static,
    ) -> Result<Self, PlaybackError> {
        Self::spawn_inner(load, decoder, open, None)
    }

    /// The replacement factory may only spawn a new decoder owner, not perform
    /// blocking source I/O on the output thread. Called after old join/drop.
    pub fn spawn_seekable<D: Device + 'static>(
        load: Ticket, decoder: DecodeWorker,
        open: impl FnOnce(Format, Ticket) -> Result<D, DeviceFault> + Send + 'static,
        replace: impl FnMut(Ticket, u64) -> Result<DecodeWorker, WorkerError> + Send + 'static,
    ) -> Result<Self, PlaybackError> {
        Self::spawn_inner(load, decoder, open, Some(Box::new(replace)))
    }

    fn spawn_inner<D: Device + 'static>(
        load: Ticket, decoder: DecodeWorker,
        open: impl FnOnce(Format, Ticket) -> Result<D, DeviceFault> + Send + 'static,
        replace: Option<SeekFactory>,
    ) -> Result<Self, PlaybackError> {
        if load.session() == 0 || load.session() != load.revision() {
            return Err(PlaybackError::InvalidTicket);
        }
        let seekable = replace.is_some();
        let (commands, receive) = mpsc::sync_channel(COMMAND_SLOTS);
        let stopped = Arc::new(AtomicBool::new(false));
        let status = Arc::new(Mutex::new(Snapshot::loading(load)));
        let (stop, published) = (stopped.clone(), status.clone());
        let handle = thread::Builder::new().name("akula-music-output".into())
            .spawn(move || run::run(load, decoder, open, replace, receive, stop, published))
            .map_err(|_| PlaybackError::Spawn)?;
        Ok(Self { load, seekable, commands, stopped, status, handle: Some(handle) })
    }

    /// Queue the exact SetPaused effect. Wait for Ready or Seeked first.
    pub fn set_paused(&self, ticket: Ticket, paused: bool) -> Result<(), PlaybackError> {
        self.enqueue(ticket, Action::Pause(paused))
    }

    /// Queue the exact reducer Seek effect. Seeked acknowledges positioning,
    /// not physical frame-accurate seek. Resume only on a fresh SetPaused.
    pub fn seek(&self, ticket: Ticket, position_ms: u64) -> Result<(), PlaybackError> {
        if !self.seekable { return Err(PlaybackError::UnsupportedSeek); }
        self.enqueue(ticket, Action::Seek(position_ms))
    }

    fn enqueue(&self, ticket: Ticket, action: Action) -> Result<(), PlaybackError> {
        if self.stopped.load(Ordering::Acquire) {
            return Err(PlaybackError::Stopped);
        }
        if ticket.owner() != self.load.owner() || ticket.session() != self.load.session()
            || ticket.revision() <= self.load.revision()
        {
            return Err(PlaybackError::InvalidTicket);
        }
        self.commands.try_send(Command { ticket, action }).map_err(|e| match e {
            TrySendError::Full(_) => PlaybackError::Full,
            TrySendError::Disconnected(_) => PlaybackError::Stopped,
        })?;
        self.wake();
        Ok(())
    }
}
