use super::{OutputError, WasapiOutput, State};
use crate::output_worker::{Device, DeviceFault};
use akula_music::playback::{Ticket, device::DeviceError};

fn fault(_: OutputError) -> DeviceFault { DeviceFault::Native }
impl Device for WasapiOutput {
    fn capacity(&self) -> usize { self.capacity_frames() }
    fn available(&mut self, t: Ticket) -> Result<usize, DeviceFault> {
        self.available_frames(t).map_err(fault)
    }
    fn confirmed(&self) -> u64 { self.confirmed_audio_frames() }
    fn prepare(&mut self, t: Ticket) -> Result<(), DeviceFault> {
        WasapiOutput::prepare(self, t).map_err(fault)
    }
    fn start(&mut self, t: Ticket) -> Result<(), DeviceFault> {
        WasapiOutput::start(self, t).map_err(fault)
    }
    fn pause(&mut self, t: Ticket) -> Result<(), DeviceFault> { WasapiOutput::pause(self, t).map_err(fault) }
    fn seek_reset(&mut self, t: Ticket) -> Result<(), DeviceFault> {
        WasapiOutput::seek_reset(self, t).map_err(fault)
    }
    fn submit(&mut self, t: Ticket, pcm: &[i16]) -> Result<(), DeviceFault> {
        WasapiOutput::submit(self, t, pcm, 0).map_err(|e| match e {
            OutputError::Ledger(DeviceError::Full | DeviceError::TooFragmented) => DeviceFault::Backpressure,
            _ => DeviceFault::Native,
        })
    }
    fn finish(&mut self, t: Ticket) -> Result<(), DeviceFault> {
        self.validate_current(t).map_err(fault)?;
        if self.state == State::Running {
            let result = unsafe { self.client.Stop() };
            self.native(result).map_err(fault)?;
        }
        // Keep Running for final settlement. No further use after finish.
        self.poll(t).map_err(fault)?;
        self.state = State::Held;
        Ok(())
    }
}
