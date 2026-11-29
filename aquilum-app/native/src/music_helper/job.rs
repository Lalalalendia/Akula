//! Windows 10+ creation-time job admission. The job handle is never inherited.
//! Not wired to the installed application until the complete launcher is accepted.
use std::{
    ffi::c_void, io, mem::size_of,
    os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle, RawHandle}, ptr,
};

const KILL_ON_CLOSE: u32 = 0x2000;
const ACTIVE_PROCESS_LIMIT: u32 = 0x0008;
const EXTENDED_LIMIT_INFORMATION: i32 = 9;
const JOB_LIST_ATTRIBUTE: usize = 0x0002_000D;
const HANDLE_LIST_ATTRIBUTE: usize = 0x0002_0002;
const MAX_ATTRIBUTE_BYTES: usize = 64 * 1024;

#[repr(C)]
struct BasicLimits {
    process_time: i64,
    job_time: i64,
    flags: u32,
    min_working_set: usize,
    max_working_set: usize,
    active_process_limit: u32,
    affinity: usize,
    priority: u32,
    scheduling: u32,
}
#[repr(C)]
struct ExtendedLimits {
    basic: BasicLimits,
    io_counters: [u64; 6],
    process_memory_limit: usize,
    job_memory_limit: usize,
    peak_process_memory: usize,
    peak_job_memory: usize,
}
#[link(name = "kernel32")]
unsafe extern "system" {
    fn CreateJobObjectW(attributes: *const c_void, name: *const u16) -> RawHandle;
    fn SetInformationJobObject(job: RawHandle, class: i32, info: *const c_void, bytes: u32) -> i32;
    fn IsProcessInJob(process: RawHandle, job: RawHandle, result: *mut i32) -> i32;
    fn InitializeProcThreadAttributeList(list: *mut c_void, count: u32, flags: u32, size: *mut usize) -> i32;
    fn UpdateProcThreadAttribute(list: *mut c_void, flags: u32, key: usize, value: *mut c_void,
        size: usize, previous: *mut c_void, returned: *mut usize) -> i32;
    fn DeleteProcThreadAttributeList(list: *mut c_void);
}

pub(super) struct Job(OwnedHandle);
impl Job {
    pub(super) fn new() -> io::Result<Self> {
        // Unnamed, default security, non-inheritable handle. The sole owner
        // lives in the parent, and no global object name can be reopened.
        let handle = unsafe { CreateJobObjectW(ptr::null(), ptr::null()) };
        if handle.is_null() { return Err(io::Error::last_os_error()); }
        // SAFETY: CreateJobObjectW returned a newly owned valid handle.
        let job = Self(unsafe { OwnedHandle::from_raw_handle(handle) });
        // SAFETY: fixed integer-only structure; zero initializes optional limits.
        let mut info: ExtendedLimits = unsafe { std::mem::zeroed() };
        info.basic.flags = KILL_ON_CLOSE | ACTIVE_PROCESS_LIMIT;
        info.basic.active_process_limit = 1;
        if unsafe { SetInformationJobObject(job.0.as_raw_handle(), EXTENDED_LIMIT_INFORMATION,
            (&info as *const ExtendedLimits).cast(), size_of::<ExtendedLimits>() as u32) } == 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(job)
    }

    pub(super) fn contains(&self, process: &OwnedHandle) -> io::Result<bool> {
        let mut result = 0;
        if unsafe { IsProcessInJob(process.as_raw_handle(), self.0.as_raw_handle(), &mut result) } == 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(result != 0)
    }

    /// The caller must pass this list to STARTUPINFOEX at CreateProcessW,
    /// never create first and attach later. Unsupported attributes fail closed.
    pub(super) fn attributes(&self) -> io::Result<JobAttributes<'_>> {
        JobAttributes::new(self, None)
    }
    pub(super) fn stdio_attributes<'a>(&'a self, handles: [&'a OwnedHandle; 3]) -> io::Result<JobAttributes<'a>> {
        JobAttributes::new(self, Some(handles))
    }
}

/// Stable aligned storage and a stable job-handle array live through deletion.
/// Borrowing Job prevents its handle from closing while the list is in use.
pub(super) struct JobAttributes<'a> {
    storage: Vec<usize>,
    _values: Box<[RawHandle; 1]>,
    _job: &'a Job,
    stdio: Option<Box<[RawHandle; 3]>>,
    _stdio_borrow: Option<[&'a OwnedHandle; 3]>,
}
impl<'a> JobAttributes<'a> {
    fn new(job: &'a Job, handles: Option<[&'a OwnedHandle; 3]>) -> io::Result<Self> {
        let count = if handles.is_some() { 2 } else { 1 };
        let mut bytes = 0;
        // The size query is documented to fail with insufficient buffer.
        let first = unsafe { InitializeProcThreadAttributeList(ptr::null_mut(), count, 0, &mut bytes) };
        let error = io::Error::last_os_error();
        if first != 0 || error.raw_os_error() != Some(122) || bytes == 0 || bytes > MAX_ATTRIBUTE_BYTES {
            return Err(io::Error::other("invalid process attribute list size query"));
        }
        let mut storage = vec![0usize; bytes.div_ceil(size_of::<usize>())];
        let ptr = storage.as_mut_ptr().cast();
        if unsafe { InitializeProcThreadAttributeList(ptr, count, 0, &mut bytes) } == 0 {
            return Err(io::Error::last_os_error());
        }
        let mut list = Self { storage, _values: Box::new([job.0.as_raw_handle()]), _job: job,
            stdio: handles.map(|h| Box::new(h.map(|v| v.as_raw_handle()))), _stdio_borrow: handles };
        if unsafe { UpdateProcThreadAttribute(list.as_mut_ptr(), 0, JOB_LIST_ATTRIBUTE,
            list._values.as_mut_ptr().cast(), size_of::<RawHandle>(), ptr::null_mut(), ptr::null_mut()) } == 0 {
            return Err(io::Error::last_os_error());
        }
        if let Some(handles) = list.stdio.as_mut() {
            let values = handles.as_mut_ptr().cast();
            if unsafe { UpdateProcThreadAttribute(list.as_mut_ptr(), 0, HANDLE_LIST_ATTRIBUTE,
                values, 3 * size_of::<RawHandle>(), ptr::null_mut(), ptr::null_mut()) } == 0 {
                return Err(io::Error::last_os_error());
            }
        }
        Ok(list)
    }
    pub(super) fn stdio_handles(&self) -> Option<[RawHandle; 3]> { self.stdio.as_deref().copied() }
    pub(super) fn as_mut_ptr(&mut self) -> *mut c_void { self.storage.as_mut_ptr().cast() }
}
impl Drop for JobAttributes<'_> {
    fn drop(&mut self) {
        // SAFETY: the initialized attribute list and its values are still alive.
        unsafe { DeleteProcThreadAttributeList(self.as_mut_ptr()); }
    }
}

#[cfg(test)]
#[path = "job_tests.rs"] mod tests;
