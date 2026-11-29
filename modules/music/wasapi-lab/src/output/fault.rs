use super::OutputError;
use crate::output_worker::DeviceFault;
use akula_music::playback::device::DeviceError;
use windows::Win32::Media::Audio::{
    AUDCLNT_E_DEVICE_INVALIDATED, AUDCLNT_E_RESOURCES_INVALIDATED, AUDCLNT_E_SERVICE_NOT_RUNNING,
};
use windows::core::HRESULT;

// HRESULT_FROM_WIN32(ERROR_NOT_FOUND), returned if no default device exists.
const NO_ENDPOINT: HRESULT = HRESULT(0x80070490u32 as i32);

pub(crate) fn classify(error: OutputError) -> DeviceFault {
    match error {
        OutputError::Native(e) if [
            AUDCLNT_E_DEVICE_INVALIDATED, AUDCLNT_E_RESOURCES_INVALIDATED,
            AUDCLNT_E_SERVICE_NOT_RUNNING, NO_ENDPOINT,
        ].contains(&e.code()) => DeviceFault::Lost,
        OutputError::Ledger(DeviceError::Full | DeviceError::TooFragmented) => DeviceFault::Backpressure,
        _ => DeviceFault::Native,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_known_invalidation_hresult_is_recoverable() {
        for code in [AUDCLNT_E_DEVICE_INVALIDATED, AUDCLNT_E_RESOURCES_INVALIDATED,
            AUDCLNT_E_SERVICE_NOT_RUNNING, NO_ENDPOINT] {
            assert_eq!(classify(OutputError::Native(windows::core::Error::from_hresult(code))), DeviceFault::Lost);
        }
        assert_eq!(classify(OutputError::Native(windows::core::Error::from_hresult(HRESULT(0x8007000eu32 as i32)))), DeviceFault::Native);
        assert_eq!(classify(OutputError::Poisoned), DeviceFault::Native);
    }
}
