//! OS capability gate; only Win7-era ntdll imports, no WinRT.
use std::io;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) struct Version { pub major: u32, pub minor: u32, pub build: u32 }

pub(super) fn supports_music(version: Version) -> bool {
    version.major > 10 || (version.major == 10 && version.build >= 17763)
}

#[repr(C)]
struct OsVersionInfoW {
    size: u32,
    major: u32,
    minor: u32,
    build: u32,
    platform: u32,
    service_pack: [u16; 128],
}
#[link(name = "ntdll")]
unsafe extern "system" {
    fn RtlGetVersion(version: *mut OsVersionInfoW) -> i32;
}

/// Query actual build even when the executable has an older compatibility manifest.
pub(super) fn actual() -> io::Result<Version> {
    let mut raw = OsVersionInfoW { size: std::mem::size_of::<OsVersionInfoW>() as u32,
        major: 0, minor: 0, build: 0, platform: 0, service_pack: [0; 128] };
    // SAFETY: correctly sized initialized RTL_OSVERSIONINFOW output storage.
    if unsafe { RtlGetVersion(&mut raw) } != 0 || raw.major == 0 {
        return Err(io::Error::other("cannot determine Windows build"));
    }
    Ok(Version { major: raw.major, minor: raw.minor, build: raw.build })
}
