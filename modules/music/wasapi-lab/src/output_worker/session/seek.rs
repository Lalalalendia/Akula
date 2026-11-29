use super::Session;
use crate::decode_worker::DecodeWorker;
use crate::output_worker::{Device, OutputPhase, PlaybackError, SeekFactory};
use akula_music::playback::Ticket;

pub(super) struct SeekState {
    requested_ms: u64,
    opened: bool,
}

impl<D: Device> Session<D> {
    /// Settle/reset old PCM; no replacement decoder before old join/drop.
    pub(in crate::output_worker) fn begin_seek(&mut self, decoder: &mut Option<DecodeWorker>,
        ticket: Ticket, requested_ms: u64) -> Result<(), PlaybackError>
    {
        let old = self.snapshot.ticket;
        if ticket.owner() != old.owner() || ticket.session() != old.session()
            || ticket.revision() <= old.revision()
        {
            return Ok(());
        }
        if self.snapshot.phase == OutputPhase::Ready {
            return Err(PlaybackError::Protocol);
        }
        if let Some(worker) = decoder { worker.cancel(); }
        let reset = self.device.seek_reset(ticket);
        // Observe confirmed old frames even if Reset failed after settlement.
        self.observe()?;
        reset?;
        self.clock.authorize(ticket, false)?;
        self.snapshot.ticket = ticket;
        self.pump.reset(ticket)?;
        self.prefill = (self.pump.format().rate() as usize).div_ceil(20).min(self.device.capacity());
        self.snapshot.phase = OutputPhase::Seeking;
        self.seek = Some(SeekState { requested_ms, opened: false });
        Ok(())
    }

    pub(in crate::output_worker) fn advance_seek(&mut self, decoder: &mut Option<DecodeWorker>,
        replace: &mut Option<SeekFactory>) -> Result<(), PlaybackError>
    {
        let Some(seek) = self.seek.as_mut() else { return Ok(()); };
        let ticket = self.snapshot.ticket;
        if !seek.opened {
            if let Some(old) = decoder.as_mut() {
                if !old.join_finished()? { return Ok(()); }
            }
            // Drop old packet pool BEFORE allocating the replacement pool.
            drop(decoder.take());
            let factory = replace.as_mut().ok_or(PlaybackError::UnsupportedSeek)?;
            *decoder = Some(factory(ticket, seek.requested_ms)?);
            seek.opened = true;
        }
        let worker = decoder.as_mut().ok_or(PlaybackError::Protocol)?;
        let Some(format) = worker.ready(ticket)? else { return Ok(()); };
        if format != self.pump.format() {
            return Err(PlaybackError::Decode(crate::decode_worker::WorkerError::FormatMismatch));
        }
        worker.set_paused(ticket, true)?;
        self.snapshot.phase = OutputPhase::Seeked { requested_ms: seek.requested_ms };
        self.seek = None;
        Ok(())
    }
}
