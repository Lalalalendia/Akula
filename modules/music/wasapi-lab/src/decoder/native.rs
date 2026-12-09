use super::DecodeError;
use crate::decode_buffer::{DecodedBlock, MAX_DECODE_BYTES};
use akula_music::playback::{Ticket, pcm::Format};
use std::marker::PhantomData;
use std::path::Path;
use std::rc::Rc;
use windows::core::HSTRING;
use windows::Win32::Media::MediaFoundation::{
    IMFSourceReader, IMFSample, IMFMediaType, MFCreateFile, MFCreateMediaType, MFCreateSourceReaderFromByteStream,
    MFShutdown, MFStartup, MFSTARTUP_LITE, MF_VERSION, MF_ACCESSMODE_READ,
    MF_FILEFLAGS_NONE, MF_OPENMODE_FAIL_IF_NOT_EXIST, MFAudioFormat_PCM, MFMediaType_Audio,
    MF_MT_AUDIO_AVG_BYTES_PER_SECOND, MF_MT_AUDIO_BITS_PER_SAMPLE, MF_MT_AUDIO_BLOCK_ALIGNMENT,
    MF_MT_AUDIO_NUM_CHANNELS, MF_MT_AUDIO_SAMPLES_PER_SECOND, MF_MT_MAJOR_TYPE, MF_MT_SUBTYPE,
    MF_SOURCE_READER_ALL_STREAMS, MF_SOURCE_READER_FIRST_AUDIO_STREAM,
};
use windows::Win32::System::Com::{CoInitializeEx, CoUninitialize, COINIT_MULTITHREADED};

pub(super) const STREAM: u32 = MF_SOURCE_READER_FIRST_AUDIO_STREAM.0 as u32;

pub(super) struct Runtime(PhantomData<Rc<()>>);

impl Runtime {
    pub(super) fn enter() -> Result<Self, DecodeError> {
        unsafe {
            CoInitializeEx(None, COINIT_MULTITHREADED).ok()?;
            if let Err(e) = MFStartup(MF_VERSION, MFSTARTUP_LITE) {
                CoUninitialize();
                return Err(e.into());
            }
        }
        Ok(Self(PhantomData))
    }
}

impl Drop for Runtime {
    fn drop(&mut self) {
        unsafe {
            let _ = MFShutdown();
            CoUninitialize();
        }
    }
}

pub(super) fn open(path: &Path) -> Result<(IMFSourceReader, Format), DecodeError> {
    let source = HSTRING::from(path.as_os_str());
    unsafe {
        // Explicit file byte stream, not URL resolution.
        let stream = MFCreateFile(MF_ACCESSMODE_READ, MF_OPENMODE_FAIL_IF_NOT_EXIST,
            MF_FILEFLAGS_NONE, &source)?;
        let reader = MFCreateSourceReaderFromByteStream(&stream, None)?;
        reader.SetStreamSelection(MF_SOURCE_READER_ALL_STREAMS.0 as u32, false)?;
        reader.SetStreamSelection(STREAM, true)?;
        let native = reader.GetNativeMediaType(STREAM, 0)?;
        let rate = native.GetUINT32(&MF_MT_AUDIO_SAMPLES_PER_SECOND)?;
        let channels = native.GetUINT32(&MF_MT_AUDIO_NUM_CHANNELS)?;
        if !(1..=2).contains(&channels) {
            return Err(DecodeError::UnsupportedFormat);
        }
        let format = Format::new(rate, channels as usize)
            .map_err(|_| DecodeError::UnsupportedFormat)?;
        let _kind = configure_pcm(&reader, rate, channels)?;
        verify_pcm(&reader, rate, channels)?;
        Ok((reader, format))
    }
}

// Retain the configured media type until verification has completed.
fn configure_pcm(reader: &IMFSourceReader, rate: u32, channels: u32) -> Result<IMFMediaType, DecodeError> {
    unsafe {
        let alignment = channels * 2;
        let kind = MFCreateMediaType()?;
        kind.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Audio)?;
        kind.SetGUID(&MF_MT_SUBTYPE, &MFAudioFormat_PCM)?;
        kind.SetUINT32(&MF_MT_AUDIO_BITS_PER_SAMPLE, 16)?;
        kind.SetUINT32(&MF_MT_AUDIO_SAMPLES_PER_SECOND, rate)?;
        kind.SetUINT32(&MF_MT_AUDIO_NUM_CHANNELS, channels)?;
        kind.SetUINT32(&MF_MT_AUDIO_BLOCK_ALIGNMENT, alignment)?;
        kind.SetUINT32(&MF_MT_AUDIO_AVG_BYTES_PER_SECOND, rate * alignment)?;
        reader.SetCurrentMediaType(STREAM, None, &kind)?;
        Ok(kind)
    }
}

fn verify_pcm(reader: &IMFSourceReader, rate: u32, channels: u32) -> Result<(), DecodeError> {
    let alignment = channels * 2;
    unsafe {
        let actual = reader.GetCurrentMediaType(STREAM)?;
        if actual.GetGUID(&MF_MT_MAJOR_TYPE)? != MFMediaType_Audio
            || actual.GetGUID(&MF_MT_SUBTYPE)? != MFAudioFormat_PCM
            || actual.GetUINT32(&MF_MT_AUDIO_BITS_PER_SAMPLE)? != 16
            || actual.GetUINT32(&MF_MT_AUDIO_SAMPLES_PER_SECOND)? != rate
            || actual.GetUINT32(&MF_MT_AUDIO_NUM_CHANNELS)? != channels
            || actual.GetUINT32(&MF_MT_AUDIO_BLOCK_ALIGNMENT)? != alignment
        {
            return Err(DecodeError::UnsupportedFormat);
        }
    }
    Ok(())
}

pub(super) fn copy_sample(sample: &IMFSample, expected: usize, ticket: Ticket,
    block: &mut DecodedBlock) -> Result<(), DecodeError> {
    // Limit checked before contiguous conversion, which may allocate natively.
    if expected == 0 || expected > MAX_DECODE_BYTES {
        return Err(DecodeError::InvalidBuffer);
    }
    unsafe {
        let buffer = sample.ConvertToContiguousBuffer()?;
        let (mut ptr, mut max, mut len) = (std::ptr::null_mut(), 0u32, 0u32);
        buffer.Lock(&mut ptr, Some(&mut max), Some(&mut len))?;
        let result = if ptr.is_null() || len as usize != expected || len > max {
            Err(DecodeError::InvalidBuffer)
        } else {
            // Borrow only for the duration of a successful Lock; copy into
            // preallocated aligned Rust storage before Unlock.
            block.load_bytes(ticket, std::slice::from_raw_parts(ptr, len as usize))
                .map_err(DecodeError::from)
        };
        buffer.Unlock()?;
        result
    }
}
