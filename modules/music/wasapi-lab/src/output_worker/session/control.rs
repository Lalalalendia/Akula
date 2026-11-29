use super::Session;
use crate::decode_worker::DecodeWorker;
use crate::output_worker::{Device, OutputPhase, PlaybackError};
use akula_music::playback::Ticket;

impl<D: Device> Session<D> {
    pub(in crate::output_worker) fn pause_command(&mut self, decoder: &mut DecodeWorker, new: Ticket, paused: bool) -> Result<(), PlaybackError> {
        let old = self.snapshot.ticket;
        if new.owner() != old.owner() || new.session() != old.session()
            || new.revision() <= old.revision()
        {
            return Ok(());
        }
        if self.snapshot.phase == OutputPhase::Seeking { return Err(PlaybackError::Protocol); }
        if paused {
            decoder.set_paused(old, true)?;
            self.device.pause(new)?;
            self.observe()?;
            self.clock.authorize(new, false)?;
            self.snapshot.phase = OutputPhase::Paused;
        } else {
            if !matches!(self.snapshot.phase, OutputPhase::Ready | OutputPhase::Paused | OutputPhase::Seeked { .. }) {
                return Err(PlaybackError::Protocol);
            }
            self.device.prepare(new)?;
            self.clock.authorize(new, true)?;
            self.snapshot.phase = OutputPhase::Priming;
        }
        // All queued PCM is from the same uninterrupted source generation.
        self.snapshot.ticket = new;
        decoder.retag(new)?;
        self.pump.retag(new)?;
        if !paused { decoder.set_paused(new, false)?; }
        Ok(())
    }
}
