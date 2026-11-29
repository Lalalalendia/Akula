use super::{DecodeError, MediaDecoder};
use akula_music::playback::Ticket;
use std::{mem::ManuallyDrop, path::Path};
use windows::core::GUID;
use windows::Win32::System::Com::StructuredStorage::{PROPVARIANT, PROPVARIANT_0, PROPVARIANT_0_0, PROPVARIANT_0_0_0};
use windows::Win32::System::Variant::VT_I8;

impl MediaDecoder {
    /// New synchronous source. The OS seek can be approximate; read_one
    /// conservatively discards earlier whole frames using sample timestamps.
    /// Success does not establish exact first-frame media position.
    pub fn open_local_at(path: &Path, generation: Ticket, requested_ms: u64) -> Result<Self, DecodeError> {
        let target = i64::try_from(requested_ms).ok()
            .and_then(|ms| ms.checked_mul(10_000)).ok_or(DecodeError::InvalidPosition)?;
        let mut decoder = Self::open_local(path, generation)?;
        if target != 0 {
            let value = PROPVARIANT {
                Anonymous: PROPVARIANT_0 {
                    Anonymous: ManuallyDrop::new(PROPVARIANT_0_0 {
                        vt: VT_I8, wReserved1: 0, wReserved2: 0, wReserved3: 0,
                        Anonymous: PROPVARIANT_0_0_0 { hVal: target },
                    }),
                },
            };
            // Primitive VT_I8 has no owned allocation to clear.
            unsafe { decoder.reader.SetCurrentPosition(&GUID::zeroed(), &value)?; }
            decoder.seek_target = Some(target);
        }
        Ok(decoder)
    }
}
