//! Shared non-shipping Win32 suspended-process boundary.
use crate::job::JobAttributes;
use std::{
    ffi::{c_void, OsString}, io, mem::size_of,
    os::windows::{ffi::{OsStrExt, OsStringExt}, io::{AsRawHandle, FromRawHandle, OwnedHandle, RawHandle}},
    path::{Path, PathBuf}, ptr,
};

const CREATE_SUSPENDED: u32 = 4;
const CREATE_NO_WINDOW: u32 = 0x0800_0000;
const EXTENDED_STARTUPINFO_PRESENT: u32 = 0x0008_0000;
const STARTF_USESTDHANDLES: u32 = 0x100;
const WAIT_OBJECT_0: u32 = 0;
const WAIT_TIMEOUT: u32 = 258;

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
    fn QueryFullProcessImageNameW(process: RawHandle, flags: u32, path: *mut u16, size: *mut u32) -> i32;
    fn ResumeThread(thread: RawHandle) -> u32;
    fn WaitForSingleObject(handle: RawHandle, timeout: u32) -> u32;
    fn GetExitCodeProcess(process: RawHandle, code: *mut u32) -> i32;
    fn TerminateProcess(process: RawHandle, code: u32) -> i32;
}

pub(crate) struct Process { process: OwnedHandle, thread: OwnedHandle }
impl Process {
    /// Internal fixed witness arguments only; never accepts user commands.
    pub(crate) fn create(path: &Path, tail: &str, attrs: Option<&mut JobAttributes<'_>>) -> io::Result<Self> {
        let units: Vec<u16> = path.as_os_str().encode_wide().collect();
        if !path.is_absolute() || units.is_empty() || units.contains(&0) || units.contains(&34) {
            return Err(io::Error::new(io::ErrorKind::InvalidInput, "invalid music witness image path"));
        }
        let cwd = path.parent().ok_or_else(|| io::Error::other("missing image parent"))?;
        let cwd: Vec<u16> = cwd.as_os_str().encode_wide().chain([0]).collect();
        let image: Vec<u16> = units.iter().copied().chain([0]).collect();
        let mut command: Vec<u16> = [34].into_iter().chain(units).chain([34, 32])
            .chain(tail.encode_utf16()).chain([0]).collect();
        // SAFETY: integer/pointer ABI structures, optional fields zero.
        let mut startup: StartupInfoEx = unsafe { std::mem::zeroed() };
        startup.startup.cb = size_of::<StartupInfo>() as u32;
        let mut flags = CREATE_SUSPENDED | CREATE_NO_WINDOW;
        let mut inherit = 0;
        if let Some(attrs) = attrs {
            startup.startup.cb = size_of::<StartupInfoEx>() as u32;
            startup.attributes = attrs.as_mut_ptr();
            flags |= EXTENDED_STARTUPINFO_PRESENT;
            if let Some([stdin, stdout, stderr]) = attrs.stdio_handles() {
                inherit = 1;
                startup.startup.flags = STARTF_USESTDHANDLES;
                startup.startup.stdin = stdin;
                startup.startup.stdout = stdout;
                startup.startup.stderr = stderr;
            }
        }
        let mut info: ProcessInfo = unsafe { std::mem::zeroed() };
        // SAFETY: absolute application, live nul-terminated buffers,
        // initialized attributes and borrowed handles; no shell or PATH search.
        if unsafe { CreateProcessW(image.as_ptr(), command.as_mut_ptr(), ptr::null(), ptr::null(),
            inherit, flags, ptr::null(), cwd.as_ptr(), &mut startup.startup, &mut info) } == 0 {
            return Err(io::Error::last_os_error());
        }
        // SAFETY: successful CreateProcessW returns valid owned handles.
        Ok(Self { process: unsafe { OwnedHandle::from_raw_handle(info.process) },
            thread: unsafe { OwnedHandle::from_raw_handle(info.thread) } })
    }

    pub(crate) fn handle(&self) -> &OwnedHandle { &self.process }
    pub(crate) fn image_path(&self) -> io::Result<PathBuf> {
        let mut buffer = vec![0u16; 32768];
        let mut len = buffer.len() as u32;
        if unsafe { QueryFullProcessImageNameW(self.process.as_raw_handle(), 0, buffer.as_mut_ptr(), &mut len) } == 0 {
            return Err(io::Error::last_os_error());
        }
        if len == 0 || len as usize >= buffer.len() { return Err(io::Error::other("invalid observed image path")); }
        Ok(PathBuf::from(OsString::from_wide(&buffer[..len as usize])))
    }
    pub(crate) fn resume(&self) -> io::Result<()> {
        if unsafe { ResumeThread(self.thread.as_raw_handle()) } != 1 {
            return Err(io::Error::other("unexpected witness suspend count"));
        }
        Ok(())
    }
    pub(crate) fn wait_exit(&self, milliseconds: u32) -> io::Result<Option<u32>> {
        if !exited(&self.process, milliseconds)? { return Ok(None); }
        let mut code = u32::MAX;
        if unsafe { GetExitCodeProcess(self.process.as_raw_handle(), &mut code) } == 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(Some(code))
    }
}
pub(crate) fn exited(handle: &OwnedHandle, milliseconds: u32) -> io::Result<bool> {
    match unsafe { WaitForSingleObject(handle.as_raw_handle(), milliseconds) } {
        WAIT_OBJECT_0 => Ok(true), WAIT_TIMEOUT => Ok(false), _ => Err(io::Error::last_os_error()),
    }
}
impl Drop for Process {
    fn drop(&mut self) {
        if !exited(&self.process, 0).unwrap_or(false) {
            unsafe { TerminateProcess(self.process.as_raw_handle(), 125); }
            let _ = exited(&self.process, 2000);
        }
    }
}
