use super::Result;
use std::io;
use windows::{core::PWSTR,Win32::System::Com::CoTaskMemFree};

/// These pointers are returned by Core Audio using the COM task allocator.
/// Preserve the entire valid string; do not compare a truncated or lossy ID.
pub(super) fn owned(raw:PWSTR)->Result<String>{
    if raw.is_null(){return Err(io::Error::other("null Core Audio string").into());}
    let result=unsafe{raw.to_string()};
    unsafe{CoTaskMemFree(Some(raw.0.cast()))};
    Ok(result?)
}
