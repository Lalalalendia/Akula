use super::{Command, Device, DeviceFault, OutputPhase, PlaybackError, Snapshot};
use crate::decode_worker::DecodeWorker;
use crate::pump::{Pump, Transfer, TransferError};
use akula_music::playback::{Ticket, pcm::Format, worker::frames::RenderedClock};

pub(super) struct Session<D> {
    device: D,
    pump: Pump,
    clock: RenderedClock,
    pub(super) snapshot: Snapshot,
    prefill: usize,
}

impl<D: Device> Session<D> {
    pub(super) fn new(load: Ticket, format: Format, device: D) -> Result<Self, PlaybackError> {
        let capacity = device.capacity();
        if capacity == 0 { return Err(PlaybackError::Protocol); }
        let prefill = (format.rate() as usize).div_ceil(20).min(capacity);
        let pump = Pump::new(format, load, 250)?;
        let clock = RenderedClock::new(load, format.rate())?;
        let mut snapshot = Snapshot::loading(load);
        snapshot.phase = OutputPhase::Ready;
        snapshot.sample_rate = Some(format.rate());
        Ok(Self { device, pump, clock, snapshot, prefill })
    }

    pub(super) fn command(&mut self, decoder: &mut DecodeWorker, command: Command) -> Result<(), PlaybackError> {
        let old = self.snapshot.ticket;
        let new = command.ticket;
        if new.owner() != old.owner() || new.session() != old.session()
            || new.revision() <= old.revision()
        {
            return Ok(());
        }
        if command.paused {
            decoder.set_paused(old, true)?;
            self.device.pause(new)?;
            self.observe()?;
            self.clock.authorize(new, false)?;
            self.snapshot.phase = OutputPhase::Paused;
        } else {
            if !matches!(self.snapshot.phase, OutputPhase::Ready | OutputPhase::Paused) {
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
        if !command.paused { decoder.set_paused(new, false)?; }
        Ok(())
    }

    pub(super) fn active(&self) -> bool {
        matches!(self.snapshot.phase, OutputPhase::Priming | OutputPhase::Playing)
    }

    pub(super) fn step(&mut self, decoder: &mut DecodeWorker) -> Result<bool, PlaybackError> {
        if !self.active() { return Ok(false); }
        let ticket = self.snapshot.ticket;
        // A bounded step: one producer packet, one device packet, no blocking
        // read from the decoder. Device operations may themselves block.
        decoder.feed(ticket, &mut self.pump)?;
        let available = self.device.available(ticket)?;
        if available > self.device.capacity() { return Err(PlaybackError::Protocol); }
        let transfer = match self.pump.transfer(ticket, available, |pcm| self.device.submit(ticket, pcm)) {
            Ok(transfer) => transfer,
            Err(TransferError::Pump(e)) => return Err(e.into()),
            Err(TransferError::Sink(DeviceFault::Backpressure)) => Transfer::Blocked,
            Err(TransferError::Sink(e)) => return Err(e.into()),
        };
        let available = self.device.available(ticket)?;
        let pending = self.device.capacity().checked_sub(available).ok_or(PlaybackError::Protocol)?;
        self.observe()?;
        let drained = transfer == Transfer::InputDrained;
        if self.snapshot.phase == OutputPhase::Priming && pending > 0
            && (pending >= self.prefill || drained)
        {
            self.device.start(ticket)?;
            self.snapshot.phase = OutputPhase::Playing;
        }
        // Source and software queues exhausted is insufficient: the device
        // must independently confirm that the last queued frames are gone.
        Ok(drained && pending == 0)
    }

    pub(super) fn finish(&mut self) -> Result<(), PlaybackError> {
        let result = self.device.finish(self.snapshot.ticket);
        // Retain already confirmed frames even if final stop/padding fails.
        self.observe()?;
        result.map_err(PlaybackError::from)
    }

    fn observe(&mut self) -> Result<(), PlaybackError> {
        self.clock.observe(self.snapshot.ticket, self.device.confirmed())?;
        self.snapshot.confirmed_frames = self.clock.frames();
        self.snapshot.listened_ms = self.clock.elapsed_ms();
        Ok(())
    }
}
