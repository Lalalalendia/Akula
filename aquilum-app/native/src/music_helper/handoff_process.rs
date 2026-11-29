//! Fixed argv, exact CreateProcessW application name, no inherited handles.
//! Only included in the non-shipping Windows integration witness.
use std::{ffi::{c_void, OsString}, io, os::windows::ffi::{OsStrExt, OsStringExt}, path::{Path, PathBuf}, ptr};

type Handle = *mut c_void;
const CREATE_SUSPENDED: u32 = 0x0000_0004;
const CREATE_NO_WINDOW: u32 = 0x0800_0000;
const WAIT_OBJECT_0: u32 = 0;
const WAIT_TIMEOUT: u32 = 258;
const WAIT_MS: u32 = 10_000;
const INVALID_ARG: &str = "--admission-witness-invalid";

#[repr(C)]
struct StartupInfoW {
    cb: u32,
    reserved: *mut u16,
    desktop: *mut u16,
    title: *mut u16,
    x: u32, y: u32, x_size: u32, y_size: u32,
    x_count: u32, y_count: u32, fill: u32, flags: u32,
    show: u16, reserved_bytes: u16,
    reserved2: *mut u8,
    stdin: Handle, stdout: Handle, stderr: Handle,
}
#[repr(C)]
struct ProcessInformation {
    process: Handle, thread: Handle, process_id: u32, thread_id: u32,
}
#[link(name = "kernel32")]
unsafe extern "system" {
    fn CreateProcessW(application: *const u16, command: *mut u16, pa: *const c_void,
        ta: *const c_void, inherit: i32, flags: u32, environment: *const c_void,
        cwd: *const u16, startup: *mut StartupInfoW, result: *mut ProcessInformation) -> i32;
    fn QueryFullProcessImageNameW(process: Handle, flags: u32, path: *mut u16, size: *mut u32) -> i32;
    fn ResumeThread(thread: Handle) -> u32;
    fn WaitForSingleObject(handle: Handle, timeout: u32) -> u32;
    fn GetExitCodeProcess(process: Handle, code: *mut u32) -> i32;
    fn TerminateProcess(process: Handle, code: u32) -> i32;
    fn CloseHandle(handle: Handle) -> i32;
}
struct Owned(Handle);
impl Drop for Owned {
    fn drop(&mut self) {
        if !self.0.is_null() {
            // SAFETY: this wrapper owns this one kernel handle.
            unsafe { CloseHandle(self.0); }
        }
    }
}

pub(super) struct Suspended {
    process: Owned,
    thread: Owned,
    exited: bool,
}
impl Suspended {
    pub(super) fn create(path: &Path) -> io::Result<Self> {
        let path_units: Vec<u16> = path.as_os_str().encode_wide().collect();
        if path_units.is_empty() || path_units.iter().any(|&u| u == 0 || u == 34) {
            return Err(io::Error::new(io::ErrorKind::InvalidInput, "invalid music image pathname"));
        }
        let cwd = path.parent().ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "missing image parent"))?;
        let cwd: Vec<u16> = cwd.as_os_str().encode_wide().chain([0]).collect();
        let application: Vec<u16> = path_units.iter().copied().chain([0]).collect();
        let mut command: Vec<u16> = [34].into_iter().chain(path_units).chain([34, 32])
            .chain(INVALID_ARG.encode_utf16()).chain([0]).collect();
        // SAFETY: integer/pointer-only ABI structs, with proper cb and zero optional fields.
        let mut startup: StartupInfoW = unsafe { std::mem::zeroed() };
        startup.cb = std::mem::size_of::<StartupInfoW>() as u32;
        let mut info: ProcessInformation = unsafe { std::mem::zeroed() };
        // SAFETY: nul-terminated buffers live across the call; writable command line;
        // no handle inheritance, no shell, absolute application, initially suspended.
        let ok = unsafe { CreateProcessW(application.as_ptr(), command.as_mut_ptr(),
            ptr::null(), ptr::null(), 0, CREATE_SUSPENDED | CREATE_NO_WINDOW,
            ptr::null(), cwd.as_ptr(), &mut startup, &mut info) };
        if ok == 0 { return Err(io::Error::last_os_error()); }
        let child = Self { process: Owned(info.process), thread: Owned(info.thread), exited: false };
        if child.process.0.is_null() || child.thread.0.is_null() {
            return Err(io::Error::other("missing created music process handles"));
        }
        Ok(child)
    }

    pub(super) fn image_path(&self) -> io::Result<PathBuf> {
        let mut buffer = vec![0u16; 32768];
        let mut len = buffer.len() as u32;
        // SAFETY: live process handle and writable path buffer with explicit capacity.
        if unsafe { QueryFullProcessImageNameW(self.process.0, 0, buffer.as_mut_ptr(), &mut len) } == 0 {
            return Err(io::Error::last_os_error());
        }
        if len == 0 || len as usize >= buffer.len() {
            return Err(io::Error::other("invalid observed music process path"));
        }
        Ok(PathBuf::from(OsString::from_wide(&buffer[..len as usize])))
    }

    pub(super) fn resume_and_wait(mut self) -> io::Result<u32> {
        // Exactly the initial suspension may be released, not an arbitrary thread.
        if unsafe { ResumeThread(self.thread.0) } != 1 {
            return Err(io::Error::other("unexpected music helper suspend count"));
        }
        match unsafe { WaitForSingleObject(self.process.0, WAIT_MS) } {
            WAIT_OBJECT_0 => self.exited = true,
            WAIT_TIMEOUT => return Err(io::Error::new(io::ErrorKind::TimedOut, "music helper witness timed out")),
            _ => return Err(io::Error::last_os_error()),
        }
        let mut code = u32::MAX;
        if unsafe { GetExitCodeProcess(self.process.0, &mut code) } == 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(code)
    }
}
impl Drop for Suspended {
    fn drop(&mut self) {
        if !self.exited && !self.process.0.is_null() {
            // No suspended or failed child survives normal error unwinding.
            // Parent hard-kill is NOT covered; 08f must add an owned Job Object.
            unsafe {
                TerminateProcess(self.process.0, 125);
                WaitForSingleObject(self.process.0, 2000);
            }
        }
    }
}
