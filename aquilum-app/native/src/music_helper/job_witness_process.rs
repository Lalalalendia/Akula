//! Test-only creation-time job witness. Never launches user or provider binaries.
use super::Job;
use std::{
    ffi::c_void, io, mem::size_of,
    os::windows::{ffi::OsStrExt, io::{AsRawHandle, FromRawHandle, OwnedHandle, RawHandle}},
    path::Path, ptr,
};

const CREATE_SUSPENDED: u32 = 4;
const EXTENDED_STARTUPINFO_PRESENT: u32 = 0x0008_0000;
const CREATE_NO_WINDOW: u32 = 0x0800_0000;
const DUPLICATE_SAME_ACCESS: u32 = 2;
const WAIT_OBJECT_0: u32 = 0;
const WAIT_TIMEOUT: u32 = 258;
pub(super) const CHILD_CASE: &str = "job::tests::child_entry";

#[repr(C)]
struct StartupInfo {
    cb: u32, reserved: *mut u16, desktop: *mut u16, title: *mut u16,
    x: u32, y: u32, x_size: u32, y_size: u32, x_count: u32, y_count: u32,
    fill: u32, flags: u32, show: u16, reserved_bytes: u16, reserved2: *mut u8,
    stdin: RawHandle, stdout: RawHandle, stderr: RawHandle,
}
#[repr(C)]
struct StartupInfoEx { startup: StartupInfo, attributes: *mut c_void }
#[repr(C)]
struct ProcessInfo { process: RawHandle, thread: RawHandle, pid: u32, tid: u32 }

#[link(name = "kernel32")]
unsafe extern "system" {
    fn CreateProcessW(application: *const u16, command: *mut u16, pa: *const c_void, ta: *const c_void,
        inherit: i32, flags: u32, environment: *const c_void, cwd: *const u16,
        startup: *mut StartupInfo, info: *mut ProcessInfo) -> i32;
    fn ResumeThread(thread: RawHandle) -> u32;
    fn TerminateProcess(process: RawHandle, exit_code: u32) -> i32;
    fn WaitForSingleObject(handle: RawHandle, timeout: u32) -> u32;
    fn GetCurrentProcess() -> RawHandle;
    fn DuplicateHandle(source: RawHandle, handle: RawHandle, target: RawHandle,
        duplicate: *mut RawHandle, access: u32, inherit: i32, flags: u32) -> i32;
}

pub(super) struct Child {
    pub(super) process: OwnedHandle,
    thread: OwnedHandle,
}
impl Child {
    pub(super) fn spawn(job: &Job) -> io::Result<Self> {
        let exe = std::env::current_exe()?;
        if !exe.is_absolute() { return Err(io::Error::other("test executable is not absolute")); }
        let units: Vec<u16> = exe.as_os_str().encode_wide().collect();
        if units.contains(&0) || units.contains(&34) { return Err(io::Error::other("invalid test image path")); }
        let image: Vec<u16> = units.iter().copied().chain([0]).collect();
        let argv = format!(" --exact {CHILD_CASE} --ignored --nocapture");
        let mut command: Vec<u16> = [34].into_iter().chain(units).chain([34])
            .chain(argv.encode_utf16()).chain([0]).collect();
        let parent = exe.parent().unwrap_or_else(|| Path::new("."));
        let cwd: Vec<u16> = parent.as_os_str().encode_wide().chain([0]).collect();
        let mut attributes = job.attributes()?;
        // SAFETY: Windows integer/pointer ABI structures, all optional fields zero.
        let mut startup: StartupInfoEx = unsafe { std::mem::zeroed() };
        startup.startup.cb = size_of::<StartupInfoEx>() as u32;
        startup.attributes = attributes.as_mut_ptr();
        let mut info: ProcessInfo = unsafe { std::mem::zeroed() };
        // Creation-time assignment closes the parent-kill gap. No handles
        // inherited; no fallback to post-creation assignment.
        if unsafe { CreateProcessW(image.as_ptr(), command.as_mut_ptr(), ptr::null(), ptr::null(),
            0, CREATE_SUSPENDED | CREATE_NO_WINDOW | EXTENDED_STARTUPINFO_PRESENT,
            ptr::null(), cwd.as_ptr(), &mut startup.startup, &mut info) } == 0 {
            return Err(io::Error::last_os_error());
        }
        // SAFETY: successful CreateProcessW returns two owned valid handles.
        let child = Self {
            process: unsafe { OwnedHandle::from_raw_handle(info.process) },
            thread: unsafe { OwnedHandle::from_raw_handle(info.thread) },
        };
        match job.contains(&child.process) {
            Ok(true) => Ok(child),
            result => {
                // Unexpected containment failure must not leak a suspended
                // child even if it is outside the job being tested.
                unsafe {
                    TerminateProcess(child.process.as_raw_handle(), 125);
                    WaitForSingleObject(child.process.as_raw_handle(), 2000);
                }
                Err(result.err().unwrap_or_else(|| io::Error::other("created child is not in job")))
            }
        }
    }

    pub(super) fn resume(&self) -> io::Result<()> {
        if unsafe { ResumeThread(self.thread.as_raw_handle()) } != 1 {
            return Err(io::Error::other("unexpected witness suspend count"));
        }
        Ok(())
    }
}

/// Duplicate a live handle from the exact owner process, not an untrusted
/// PID lookup. The owner keeps that handle open until the test kills it.
pub(super) fn duplicate_from(owner: RawHandle, raw: usize) -> io::Result<OwnedHandle> {
    if raw == 0 || raw == usize::MAX { return Err(io::Error::other("invalid child witness handle")); }
    let mut handle = ptr::null_mut();
    if unsafe { DuplicateHandle(owner, raw as RawHandle, GetCurrentProcess(), &mut handle,
        0, 0, DUPLICATE_SAME_ACCESS) } == 0 {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: duplicate is a new, non-inherited owned handle.
    Ok(unsafe { OwnedHandle::from_raw_handle(handle) })
}

pub(super) fn exited(process: &OwnedHandle, timeout_ms: u32) -> io::Result<bool> {
    match unsafe { WaitForSingleObject(process.as_raw_handle(), timeout_ms) } {
        WAIT_OBJECT_0 => Ok(true),
        WAIT_TIMEOUT => Ok(false),
        _ => Err(io::Error::last_os_error()),
    }
}
