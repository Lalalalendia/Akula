//! Local file Media Foundation reader, owned by a dedicated decoder thread.
//! Synchronous native I/O may block: never call on the UI or render owner.
mod local;
mod native;
use crate::decode_buffer::{BlockError, DecodedBlock};
mod read;
mod seek;
mod access;
use akula_music::playback::Ticket;
use native::Runtime;
use std::path::Path;
use windows::Win32::Media::MediaFoundation::IMFSourceReader;

#[derive(Debug)]
pub enum DecodeError {
    Io(std::io::Error),
    Native(windows::core::Error),
    Block(BlockError),
    InvalidPath,
    InvalidPosition,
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
    seek_target: Option<i64>,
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
        Ok(Self { reader, block, eof: false, failed: false, seek_target: None, _runtime: runtime })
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
}
