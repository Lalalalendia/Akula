//! Anonymous unidirectional pipes. Parent ends are never inheritable.
//! Only the three explicitly duplicated child ends go into HANDLE_LIST.
use std::{fs::File, io, os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle, RawHandle}, ptr};
use std::ffi::c_void;

const DUPLICATE_SAME_ACCESS: u32 = 2;
#[link(name = "kernel32")]
unsafe extern "system" {
    fn CreatePipe(read: *mut RawHandle, write: *mut RawHandle, security: *const c_void, size: u32) -> i32;
    fn GetCurrentProcess() -> RawHandle;
    fn DuplicateHandle(source: RawHandle, handle: RawHandle, target: RawHandle,
        duplicate: *mut RawHandle, access: u32, inherit: i32, flags: u32) -> i32;
}
pub(crate) struct ParentEnds {
    pub(crate) input: File,
    pub(crate) output: File,
    pub(crate) diagnostics: File,
}
pub(crate) struct ChildEnds {
    input: OwnedHandle,
    output: OwnedHandle,
    diagnostics: OwnedHandle,
}
impl ChildEnds {
    pub(crate) fn handles(&self) -> [&OwnedHandle; 3] { [&self.input, &self.output, &self.diagnostics] }
}
fn pair() -> io::Result<(OwnedHandle, OwnedHandle)> {
    let (mut read, mut write) = (ptr::null_mut(), ptr::null_mut());
    // Null security attributes => both initial ends are non-inheritable.
    if unsafe { CreatePipe(&mut read, &mut write, ptr::null(), 4096) } == 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(unsafe { (OwnedHandle::from_raw_handle(read), OwnedHandle::from_raw_handle(write)) })
}
fn inherit_only_end(handle: OwnedHandle) -> io::Result<OwnedHandle> {
    let mut inherited = ptr::null_mut();
    let process = unsafe { GetCurrentProcess() };
    if unsafe { DuplicateHandle(process, handle.as_raw_handle(), process, &mut inherited,
        0, 1, DUPLICATE_SAME_ACCESS) } == 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(unsafe { OwnedHandle::from_raw_handle(inherited) })
}
pub(crate) fn private_stdio() -> io::Result<(ParentEnds, ChildEnds)> {
    let (child_in, parent_in) = pair()?;
    let (parent_out, child_out) = pair()?;
    let (parent_err, child_err) = pair()?;
    let child = ChildEnds {
        input: inherit_only_end(child_in)?,
        output: inherit_only_end(child_out)?,
        diagnostics: inherit_only_end(child_err)?,
    };
    let parent = ParentEnds { input: parent_in.into(), output: parent_out.into(), diagnostics: parent_err.into() };
    Ok((parent, child))
}
#[cfg(test)]
mod tests {
    use super::*;
    #[link(name = "kernel32")]
    unsafe extern "system" { fn GetHandleInformation(handle: RawHandle, flags: *mut u32) -> i32; }
    fn inheritable(handle: RawHandle) -> bool {
        let mut flags = 0;
        assert_ne!(unsafe { GetHandleInformation(handle, &mut flags) }, 0);
        flags & 1 != 0
    }
    #[test]
    fn only_child_ends_can_be_inherited() {
        let (parent, child) = private_stdio().unwrap();
        for file in [&parent.input, &parent.output, &parent.diagnostics] {
            assert!(!inheritable(file.as_raw_handle()));
        }
        for handle in child.handles() { assert!(inheritable(handle.as_raw_handle())); }
    }
}
