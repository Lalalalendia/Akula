//! Win7-era file identity from an actual open handle (not timestamps or names).
use std::{fs::File, io, os::windows::io::AsRawHandle, ffi::c_void};

#[repr(C)]
struct FileInformation {
    attributes: u32,
    creation: [u32; 2],
    last_access: [u32; 2],
    last_write: [u32; 2],
    volume_serial: u32,
    size_high: u32,
    size_low: u32,
    links: u32,
    index_high: u32,
    index_low: u32,
}

#[link(name = "kernel32")]
unsafe extern "system" {
    fn GetFileInformationByHandle(file: *mut c_void, info: *mut FileInformation) -> i32;
}

fn file_id(file: &File) -> io::Result<(u32, u64)> {
    // SAFETY: FileInformation is the fixed integer-only Win32 structure;
    // the live File owns a valid handle and the API writes initialized fields.
    let mut info: FileInformation = unsafe { std::mem::zeroed() };
    if unsafe { GetFileInformationByHandle(file.as_raw_handle(), &mut info) } == 0 {
        return Err(io::Error::last_os_error());
    }
    let index = (u64::from(info.index_high) << 32) | u64::from(info.index_low);
    if index == 0 {
        return Err(io::Error::new(io::ErrorKind::Unsupported, "stable Windows file ID unavailable"));
    }
    Ok((info.volume_serial, index))
}

pub(super) fn same_file(a: &File, b: &File) -> io::Result<bool> {
    Ok(file_id(a)? == file_id(b)?)
}
