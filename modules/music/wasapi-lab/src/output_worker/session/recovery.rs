use super::Session;
use crate::decode_worker::DecodeWorker;
use crate::output_worker::{Device, DeviceFault, OutputPhase, PlaybackError};
use akula_music::playback::Ticket;

impl<D: Device> Session<D> {
    /// Handle only classified endpoint invalidation in a recoverable session.
    /// Current clock receipts remain valid; never poll an invalid endpoint.
    pub(in crate::output_worker) fn recover_loss(&mut self,
        decoder: &mut Option<DecodeWorker>, attempted: Option<Ticket>,
        error: PlaybackError) -> Result<(), PlaybackError>
    {
        if error != PlaybackError::Device(DeviceFault::Lost) || !self.device.recoverable() {
            return Err(error);
        }
        if let Some(worker) = decoder.as_ref() { worker.cancel(); }
        self.observe()?;
        self.device.abandon()?;
        self.seek = None;
        self.snapshot.phase = OutputPhase::DeviceLost;
        if let Some(ticket) = attempted { self.fence_lost(ticket)?; }
        Ok(())
    }

    /// A pause/resume issued while unavailable only fences the command.
    /// No new endpoint or decoder until an explicit, positioned seek.
    pub(in crate::output_worker) fn fence_lost(&mut self, ticket: Ticket) -> Result<(), PlaybackError> {
        let old = self.snapshot.ticket;
        if ticket.owner() != old.owner() || ticket.session() != old.session()
            || ticket.revision() <= old.revision() { return Ok(()); }
        self.clock.authorize(ticket, false)?;
        self.snapshot.ticket = ticket;
        self.pump.reset(ticket)?;
        Ok(())
    }

    pub(in crate::output_worker) fn reap_lost(&mut self, decoder: &mut Option<DecodeWorker>) -> Result<(), PlaybackError> {
        if self.snapshot.phase == OutputPhase::DeviceLost {
            if let Some(old) = decoder.as_mut() {
                if old.join_finished()? { drop(decoder.take()); }
            }
        }
        Ok(())
    }
}
