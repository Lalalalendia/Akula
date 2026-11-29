//! Device replacement on the existing output owner. Never retain two endpoints.
use super::PlaybackError;
use akula_music::playback::{Ticket, pcm::Format};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum DeviceFault {
    Backpressure,
    Native,
    Lost,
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

pub(super) type Reopen<D> = Box<dyn FnMut(Format, Ticket) -> Result<D, DeviceFault> + Send>;

pub(super) struct Endpoint<D> {
    device: Option<D>,
    reopen: Option<Reopen<D>>,
    load: Ticket,
    format: Format,
    retired: u64,
}

impl<D: Device> Endpoint<D> {
    pub(super) fn new(device: D, reopen: Option<Reopen<D>>, load: Ticket, format: Format) -> Self {
        Self { device: Some(device), reopen, load, format, retired: 0 }
    }

    pub(super) fn recoverable(&self) -> bool { self.reopen.is_some() }

    pub(super) fn confirmed(&self) -> Result<u64, PlaybackError> {
        self.retired.checked_add(self.device.as_ref().map_or(0, Device::confirmed))
            .ok_or(PlaybackError::Protocol)
    }

    /// Retire only already confirmed receipts; no final poll of an invalid
    /// endpoint, and no credit for its unknown padding or pending PCM.
    pub(super) fn abandon(&mut self) -> Result<(), PlaybackError> {
        self.retired = self.confirmed()?;
        drop(self.device.take());
        Ok(())
    }

    pub(super) fn capacity(&self) -> usize {
        self.device.as_ref().map_or(0, Device::capacity)
    }

    fn current(&mut self) -> Result<&mut D, DeviceFault> {
        self.device.as_mut().ok_or(DeviceFault::Lost)
    }

    pub(super) fn available(&mut self, t: Ticket) -> Result<usize, DeviceFault> {
        self.current()?.available(t)
    }
    pub(super) fn prepare(&mut self, t: Ticket) -> Result<(), DeviceFault> {
        self.current()?.prepare(t)
    }
    pub(super) fn start(&mut self, t: Ticket) -> Result<(), DeviceFault> {
        self.current()?.start(t)
    }
    pub(super) fn pause(&mut self, t: Ticket) -> Result<(), DeviceFault> {
        self.current()?.pause(t)
    }
    pub(super) fn submit(&mut self, t: Ticket, pcm: &[i16]) -> Result<(), DeviceFault> {
        self.current()?.submit(t, pcm)
    }
    pub(super) fn finish(&mut self, t: Ticket) -> Result<(), DeviceFault> {
        match self.device.as_mut() { Some(d) => d.finish(t), None => Ok(()) }
    }

    /// Reopen starts at the original load ticket with zero device receipts,
    /// then applies the new held seek revision. The retired total is separate.
    /// On unavailable default endpoint, the slot stays empty for another seek.
    pub(super) fn seek_reset(&mut self, t: Ticket) -> Result<(), DeviceFault> {
        if let Some(device) = self.device.as_mut() { return device.seek_reset(t); }
        let reopen = self.reopen.as_mut().ok_or(DeviceFault::Lost)?;
        let mut next = reopen(self.format, self.load)?;
        if next.capacity() == 0 || next.confirmed() != 0 { return Err(DeviceFault::Native); }
        next.seek_reset(t)?;
        self.device = Some(next);
        Ok(())
    }
}
