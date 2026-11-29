//! Local file Media Foundation reader, owned by a dedicated decoder thread.
//! Synchronous native I/O may block: never call on the UI or render owner.
mod local;
mod native;
use crate::decode_buffer::{BlockError, DecodedBlock, MAX_DECODE_BYTES};
use crate::pump::Pump;
use akula_music::playback::{Ticket, pcm::Format};
use native::Runtime;
use std::path::Path;
use windows::Win32::Media::MediaFoundation::{
    IMFSourceReader, MF_SOURCE_READERF_ENDOFSTREAM, MF_SOURCE_READERF_STREAMTICK,
};

#[derive(Debug)]
pub enum DecodeError {
    Io(std::io::Error),
    Native(windows::core::Error),
    Block(BlockError),
    InvalidPath,
    UnsupportedFormat,
    InvalidBuffer,
    UnexpectedFlags(u32),
    Poisoned,
}

impl From<windows::core::Error> for DecodeError {
    fn from(error: windows::core::Error) -> Self {
        Self::Native(error)
    }
}

impl From<BlockError> for DecodeError {
    fn from(error: BlockError) -> Self {
        Self::Block(error)
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum DecodeStep {
    Pending(usize),
    NoProgress,
    End,
}

pub struct MediaDecoder {
    reader: IMFSourceReader,
    block: DecodedBlock,
    eof: bool,
    failed: bool,
    // Source reader released before MFShutdown and CoUninitialize.
    _runtime: Runtime,
}

impl MediaDecoder {
    /// Trusted, explicitly selected local files only. No URL/playlist backend.
    /// Native codec availability and actual output format determine support.
    pub fn open_local(path: &Path, load: Ticket) -> Result<Self, DecodeError> {
        let path = local::validate(path)?;
        let runtime = Runtime::enter()?;
        let (reader, format) = native::open(&path)?;
        let block = DecodedBlock::new(format, load)?;
        Ok(Self { reader, block, eof: false, failed: false, _runtime: runtime })
    }

    pub fn format(&self) -> Format {
        self.block.format()
    }

    /// Retag only a quiesced same-session producer for pause/resume.
    pub fn retag(&mut self, ticket: Ticket) -> Result<(), DecodeError> {
        if self.failed {
            return Err(DecodeError::Poisoned);
        }
        Ok(self.block.retag(ticket)?)
    }

    /// One source read at most; no native read while a suffix is pending.
    /// Pending may also describe the final sample; End follows after it drains.
    pub fn read_next(&mut self, ticket: Ticket) -> Result<DecodeStep, DecodeError> {
        if self.failed {
            return Err(DecodeError::Poisoned);
        }
        self.block.check(ticket)?;
        let pending = self.block.pending_frames();
        if pending != 0 {
            return Ok(DecodeStep::Pending(pending));
        }
        if self.eof {
            return Ok(DecodeStep::End);
        }
        let result = self.read_one(ticket);
        if result.is_err() {
            self.failed = true;
        }
        result
    }

    pub fn feed(&mut self, ticket: Ticket, pump: &mut Pump) -> Result<usize, DecodeError> {
        if self.failed {
            return Err(DecodeError::Poisoned);
        }
        Ok(self.block.feed(ticket, pump)?)
    }

    fn read_one(&mut self, ticket: Ticket) -> Result<DecodeStep, DecodeError> {
        let (mut flags, mut sample) = (0u32, None);
        unsafe {
            self.reader.ReadSample(native::STREAM, 0, None, Some(&mut flags), None, Some(&mut sample))?;
        }
        let allowed = (MF_SOURCE_READERF_ENDOFSTREAM.0 | MF_SOURCE_READERF_STREAMTICK.0) as u32;
        // Abort rather than reinterpret changed or invalid PCM format.
        if flags & !allowed != 0 {
            return Err(DecodeError::UnexpectedFlags(flags));
        }
        self.eof = flags & MF_SOURCE_READERF_ENDOFSTREAM.0 as u32 != 0;
        if let Some(sample) = sample {
            let total = unsafe { sample.GetTotalLength()? } as usize;
            if total > MAX_DECODE_BYTES {
                return Err(BlockError::Oversize.into());
            }
            if total != 0 {
                native::copy_sample(&sample, total, ticket, &mut self.block)?;
            }
        }
        let pending = self.block.pending_frames();
        Ok(if pending != 0 { DecodeStep::Pending(pending) }
            else if self.eof { DecodeStep::End }
            else { DecodeStep::NoProgress })
    }
}
