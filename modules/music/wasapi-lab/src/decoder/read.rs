use super::{DecodeError, DecodeStep, MediaDecoder, native};
use crate::decode_buffer::{BlockError, MAX_DECODE_BYTES};
use akula_music::playback::Ticket;
use windows::Win32::Media::MediaFoundation::{MF_SOURCE_READERF_ENDOFSTREAM, MF_SOURCE_READERF_STREAMTICK};

impl MediaDecoder {
    pub(super) fn read_one(&mut self, ticket: Ticket) -> Result<DecodeStep, DecodeError> {
        let (mut flags, mut timestamp, mut sample) = (0u32, 0i64, None);
        unsafe {
            self.reader.ReadSample(native::STREAM, 0, None, Some(&mut flags), Some(&mut timestamp), Some(&mut sample))?;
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
                if let Some(target) = self.seek_target {
                    self.block.discard_before(ticket, timestamp, target)?;
                }
            }
        }
        let pending = self.block.pending_frames();
        Ok(if pending != 0 { DecodeStep::Pending(pending) }
            else if self.eof { DecodeStep::End }
            else { DecodeStep::NoProgress })
    }
}
