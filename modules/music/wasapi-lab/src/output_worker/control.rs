mod spawn;
use super::{Action, Command, OutputWorker, PlaybackError, Ticket};
use std::sync::{atomic::Ordering, mpsc::TrySendError};

impl OutputWorker {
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
