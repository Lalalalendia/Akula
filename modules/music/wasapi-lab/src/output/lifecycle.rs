use super::{OutputError, WasapiOutput};
use akula_music::playback::Ticket;
use akula_music::playback::device::Transition;

#[derive(Clone, Copy, Eq, PartialEq)]
pub(super) enum State {
    Held,
    Prepared,
    Running,
    Failed,
}

impl WasapiOutput {
    /// Authorize a new revision without starting the device. Only this
    /// preparation or the running state admits submissions.
    pub fn prepare(&mut self, ticket: Ticket) -> Result<(), OutputError> {
        self.validate_transition(ticket)?;
        if self.state != State::Held {
            return Err(OutputError::InvalidState);
        }
        self.poll(self.ticket)?;
        self.ledger.advance(ticket, true, Transition::Retain)?;
        self.ticket = ticket;
        self.state = State::Prepared;
        Ok(())
    }

    /// Prime at least one frame before starting. The host chooses how much
    /// to prefill, including a short track or a retained pause queue.
    pub fn start(&mut self, ticket: Ticket) -> Result<(), OutputError> {
        self.validate_current(ticket)?;
        if self.state != State::Prepared {
            return Err(OutputError::InvalidState);
        }
        self.poll(ticket)?;
        if self.ledger.pending_frames() == 0 {
            return Err(OutputError::InvalidState);
        }
        let result = unsafe { self.client.Start() };
        self.native(result)?;
        self.state = State::Running;
        Ok(())
    }

    /// Stop, settle the old ticket, then fence and retain the paused queue.
    pub fn pause(&mut self, ticket: Ticket) -> Result<(), OutputError> {
        self.transition_held(ticket, Transition::Retain)
    }

    /// Stop and settle, then reset. Never credit discarded queued frames.
    pub fn seek_reset(&mut self, ticket: Ticket) -> Result<(), OutputError> {
        self.transition_held(ticket, Transition::Reset)
    }

    fn transition_held(&mut self, ticket: Ticket, mode: Transition) -> Result<(), OutputError> {
        self.validate_transition(ticket)?;
        if self.state == State::Running {
            let result = unsafe { self.client.Stop() };
            self.native(result)?;
        }
        // Keep Running during the final observation, after a successful Stop.
        self.poll(self.ticket)?;
        if mode == Transition::Reset {
            let result = unsafe { self.client.Reset() };
            self.native(result)?;
        }
        if let Err(e) = self.ledger.advance(ticket, false, mode) {
            return Err(self.poison(e.into()));
        }
        self.ticket = ticket;
        self.state = State::Held;
        Ok(())
    }

    /// A prepared/held endpoint must not consume frames. Treat inconsistent
    /// padding as a failure, even if the ledger has authorized a new ticket.
    pub fn poll(&mut self, ticket: Ticket) -> Result<u64, OutputError> {
        self.validate_current(ticket)?;
        let result = unsafe { self.client.GetCurrentPadding() };
        let padding = self.native(result)? as usize;
        if self.state != State::Running && padding != self.ledger.pending_frames() {
            return Err(self.poison(OutputError::InvalidState));
        }
        match self.ledger.observe_padding(ticket, padding) {
            Ok(frames) => Ok(frames),
            Err(e) => Err(self.poison(e.into())),
        }
    }

    pub fn available_frames(&mut self, ticket: Ticket) -> Result<usize, OutputError> {
        self.poll(ticket)?;
        Ok(self.capacity - self.ledger.pending_frames())
    }

    pub(super) fn validate_current(&self, ticket: Ticket) -> Result<(), OutputError> {
        if self.state == State::Failed {
            return Err(OutputError::Poisoned);
        }
        if self.ticket != ticket {
            return Err(OutputError::InvalidTicket);
        }
        Ok(())
    }

    fn validate_transition(&self, ticket: Ticket) -> Result<(), OutputError> {
        self.validate_current(self.ticket)?;
        if ticket.owner() != self.ticket.owner() || ticket.session() != self.ticket.session()
            || ticket.revision() <= self.ticket.revision()
        {
            return Err(OutputError::InvalidTicket);
        }
        Ok(())
    }

    pub(super) fn native<T>(&mut self, result: windows::core::Result<T>) -> Result<T, OutputError> {
        result.map_err(|e| self.poison(e.into()))
    }

    pub(super) fn poison(&mut self, error: OutputError) -> OutputError {
        self.state = State::Failed;
        let _ = unsafe { self.client.Stop() };
        error
    }
}
