use akula_music::playback::Ticket;
use akula_music::playback::device::{DeviceError, DeviceLedger, Transition};
use akula_music::playback::pcm::Format;
use std::marker::PhantomData;
use std::rc::Rc;
use windows::Win32::Media::Audio::{
    AUDCLNT_SHAREMODE_SHARED, AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM,
    AUDCLNT_STREAMFLAGS_SRC_DEFAULT_QUALITY, IAudioClient, IAudioRenderClient,
    IMMDeviceEnumerator, MMDeviceEnumerator, WAVEFORMATEX, eConsole, eRender,
};
use windows::Win32::System::Com::{
    CLSCTX_ALL, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx, CoUninitialize,
};

#[derive(Debug)]
pub enum OutputError {
    Native(windows::core::Error),
    Ledger(DeviceError),
    UnsupportedChannels,
    InvalidPacket,
    InvalidTicket,
    InvalidState,
    NullBuffer,
    Poisoned,
}

impl From<windows::core::Error> for OutputError {
    fn from(e: windows::core::Error) -> Self {
        Self::Native(e)
    }
}

impl From<DeviceError> for OutputError {
    fn from(e: DeviceError) -> Self {
        Self::Ledger(e)
    }
}

struct Apartment(PhantomData<Rc<()>>);

impl Apartment {
    fn enter() -> Result<Self, OutputError> {
        unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok()? };
        Ok(Self(PhantomData))
    }
}

impl Drop for Apartment {
    fn drop(&mut self) {
        unsafe { CoUninitialize() };
    }
}

/// Dedicated shared-mode stream, owned and dropped on the opening thread.
/// No decoder, background polling, mutex, or allocation in the packet path.
pub struct WasapiOutput {
    render: IAudioRenderClient,
    client: IAudioClient,
    ledger: DeviceLedger,
    format: Format,
    ticket: Ticket,
    capacity: usize,
    running: bool,
    failed: bool,
    // COM must outlive both interfaces. Rc marker also prevents Send/Sync.
    _apartment: Apartment,
}

impl WasapiOutput {
    /// Mono/stereo PCM16 only. Wider channel layouts need WAVEFORMATEXTENSIBLE.
    /// Open on a dedicated STA worker, not a UI or decoder callback.
    pub fn open(format: Format, load: Ticket) -> Result<Self, OutputError> {
        if format.channels() > 2 {
            return Err(OutputError::UnsupportedChannels);
        }
        let apartment = Apartment::enter()?;
        let (client, render, capacity) = unsafe {
            let devices: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
            let device = devices.GetDefaultAudioEndpoint(eRender, eConsole)?;
            let client: IAudioClient = device.Activate(CLSCTX_ALL, None)?;
            let block = (format.channels() * 2) as u16;
            let wave = WAVEFORMATEX {
                wFormatTag: 1,
                nChannels: format.channels() as u16,
                nSamplesPerSec: format.rate(),
                nAvgBytesPerSec: format.rate() * u32::from(block),
                nBlockAlign: block,
                wBitsPerSample: 16,
                cbSize: 0,
            };
            let flags = AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM | AUDCLNT_STREAMFLAGS_SRC_DEFAULT_QUALITY;
            client.Initialize(AUDCLNT_SHAREMODE_SHARED, flags, 2_000_000, 0, &wave, None)?;
            let capacity = client.GetBufferSize()? as usize;
            let render: IAudioRenderClient = client.GetService()?;
            (client, render, capacity)
        };
        let ledger = DeviceLedger::new(format, load, capacity)?;
        Ok(Self {
            render, client, ledger, format, ticket: load, capacity,
            running: false, failed: false, _apartment: apartment,
        })
    }

    pub fn capacity_frames(&self) -> usize {
        self.capacity
    }

    /// Retained, already confirmed source frames only; safe to read after loss.
    pub fn confirmed_audio_frames(&self) -> u64 {
        self.ledger.confirmed_audio_frames()
    }

    pub fn resume(&mut self, ticket: Ticket) -> Result<(), OutputError> {
        self.validate_transition(ticket)?;
        if self.running {
            return Err(OutputError::InvalidState);
        }
        self.ledger.advance(ticket, true, Transition::Retain)?;
        self.ticket = ticket;
        let result = unsafe { self.client.Start() };
        self.native(result)?;
        self.running = true;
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
        if self.running {
            let result = unsafe { self.client.Stop() };
            self.native(result)?;
            self.running = false;
        }
        // The ledger is still on the old authorization during settlement.
        self.poll(self.ticket)?;
        if mode == Transition::Reset {
            let result = unsafe { self.client.Reset() };
            self.native(result)?;
        }
        if let Err(e) = self.ledger.advance(ticket, false, mode) {
            return Err(self.poison(e.into()));
        }
        self.ticket = ticket;
        Ok(())
    }

    /// An ordered padding receipt; failure is never interpreted as zero.
    pub fn poll(&mut self, ticket: Ticket) -> Result<u64, OutputError> {
        self.validate_current(ticket)?;
        let result = unsafe { self.client.GetCurrentPadding() };
        let padding = self.native(result)? as usize;
        match self.ledger.observe_padding(ticket, padding) {
            Ok(frames) => Ok(frames),
            Err(e) => Err(self.poison(e.into())),
        }
    }

    /// Caller retains the borrowed input until success. On Full/fragmentation
    /// retry later with the same packet. On native failure abandon this stream.
    /// Silence is generated in-place, not read from caller-provided samples.
    pub fn submit(&mut self, ticket: Ticket, audio: &[i16], silence: usize) -> Result<(), OutputError> {
        self.validate_current(ticket)?;
        if !self.running {
            return Err(OutputError::InvalidState);
        }
        let pull = super::packet::shape(self.format, audio.len(), silence, self.capacity)
            .ok_or(OutputError::InvalidPacket)?;
        self.poll(ticket)?;
        self.ledger.check_submission(ticket, pull)?;
        let frames = pull.audio_frames + pull.silence_frames;
        if frames == 0 {
            return Ok(());
        }
        let result = unsafe { self.render.GetBuffer(frames as u32) };
        let target = self.native(result)?;
        if target.is_null() {
            let _ = unsafe { self.render.ReleaseBuffer(0, 0) };
            return Err(self.poison(OutputError::NullBuffer));
        }
        // Bounds are checked by shape/ledger; the device allocated this packet.
        // GetBuffer and ReleaseBuffer always execute on the same owner thread.
        let audio_bytes = std::mem::size_of_val(audio);
        unsafe {
            std::ptr::copy_nonoverlapping(audio.as_ptr().cast::<u8>(), target, audio_bytes);
            std::ptr::write_bytes(target.add(audio_bytes), 0, silence * self.format.channels() * 2);
        }
        let result = unsafe { self.render.ReleaseBuffer(frames as u32, 0) };
        self.native(result)?;
        if let Err(e) = self.ledger.record_submission(ticket, pull) {
            return Err(self.poison(e.into()));
        }
        Ok(())
    }

    fn validate_current(&self, ticket: Ticket) -> Result<(), OutputError> {
        if self.failed {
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

    fn native<T>(&mut self, result: windows::core::Result<T>) -> Result<T, OutputError> {
        result.map_err(|e| self.poison(e.into()))
    }

    fn poison(&mut self, error: OutputError) -> OutputError {
        self.failed = true;
        self.running = false;
        let _ = unsafe { self.client.Stop() };
        error
    }
}

impl Drop for WasapiOutput {
    fn drop(&mut self) {
        // Best effort only. Unconfirmed audio is never credited during Drop.
        let _ = unsafe { self.client.Stop() };
    }
}
