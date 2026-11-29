//! Fixed test executable launch and exact live-handle witness.
use super::Job;
use crate::process_api::Process;
pub(super) use crate::process_api::exited;
use std::{io, os::windows::io::{FromRawHandle, OwnedHandle, RawHandle}, ptr};

const DUPLICATE_SAME_ACCESS: u32 = 2;
pub(super) const CHILD_CASE: &str = "job::tests::child_entry";

#[link(name = "kernel32")]
unsafe extern "system" {
    fn GetCurrentProcess() -> RawHandle;
    fn DuplicateHandle(source: RawHandle, handle: RawHandle, target: RawHandle,
        duplicate: *mut RawHandle, access: u32, inherit: i32, flags: u32) -> i32;
}
pub(super) fn spawn(job: &Job) -> io::Result<Process> {
    let exe = std::env::current_exe()?;
    let argv = format!("--exact {CHILD_CASE} --ignored --nocapture");
    let mut attrs = job.attributes()?;
    let child = Process::create(&exe, &argv, Some(&mut attrs))?;
    if !job.contains(child.handle())? { return Err(io::Error::other("created child is not in job")); }
    Ok(child)
}
/// Duplicate an existing exact child handle, not a PID.
pub(super) fn duplicate_from(owner: RawHandle, raw: usize) -> io::Result<OwnedHandle> {
    if raw == 0 || raw == usize::MAX { return Err(io::Error::other("invalid child witness handle")); }
    let mut handle = ptr::null_mut();
    if unsafe { DuplicateHandle(owner, raw as RawHandle, GetCurrentProcess(), &mut handle,
        0, 0, DUPLICATE_SAME_ACCESS) } == 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(unsafe { OwnedHandle::from_raw_handle(handle) })
}
