//! Windows 7-compatible process/job APIs. No additional shipped helper image.
use std::{ffi::{c_void,OsString},mem::size_of,
    os::windows::{ffi::OsStringExt,io::{AsRawHandle,FromRawHandle,OwnedHandle,RawHandle}},
    path::PathBuf,process::Child,ptr};

#[repr(C)]
struct Basic {
    process_time:i64,job_time:i64,flags:u32,min_working_set:usize,max_working_set:usize,
    active_process_limit:u32,affinity:usize,priority:u32,scheduling:u32,
}
#[repr(C)]
struct Extended {
    basic:Basic,io_counters:[u64;6],process_memory_limit:usize,job_memory_limit:usize,
    peak_process_memory:usize,peak_job_memory:usize,
}
#[link(name="kernel32")]
unsafe extern "system" {
    fn GetSystemDirectoryW(buffer:*mut u16,size:u32)->u32;
    fn CreateJobObjectW(attributes:*const c_void,name:*const u16)->RawHandle;
    fn SetInformationJobObject(job:RawHandle,class:i32,info:*const c_void,bytes:u32)->i32;
    fn AssignProcessToJobObject(job:RawHandle,process:RawHandle)->i32;
}
pub(super) fn powershell()->Result<PathBuf,()> {
    let mut buf=vec![0u16;32768];
    // SAFETY: writable buffer with the reported capacity in UTF-16 units.
    let len=unsafe{GetSystemDirectoryW(buf.as_mut_ptr(),buf.len() as u32)} as usize;
    if len==0 || len>=buf.len(){return Err(());}
    let path=PathBuf::from(OsString::from_wide(&buf[..len]))
        .join("WindowsPowerShell").join("v1.0").join("powershell.exe");
    if !path.is_absolute() || !path.is_file(){return Err(());}
    Ok(path)
}

pub(super) struct Job(OwnedHandle);
impl Job {
    pub(super) fn new()->Result<Self,()> {
        // SAFETY: unnamed, default-security, non-inheritable job handle.
        let raw=unsafe{CreateJobObjectW(ptr::null(),ptr::null())};
        if raw.is_null(){return Err(());}
        let job=Self(unsafe{OwnedHandle::from_raw_handle(raw)});
        // SAFETY: integer-only ABI structure; optional fields zeroed.
        let mut info:Extended=unsafe{std::mem::zeroed()};
        info.basic.flags=0x2000|0x0008;
        info.basic.active_process_limit=1;
        if unsafe{SetInformationJobObject(job.0.as_raw_handle(),9,
            (&info as *const Extended).cast(),size_of::<Extended>() as u32)}==0{return Err(());}
        Ok(job)
    }
    pub(super) fn assign(&self,child:&Child)->Result<(),()> {
        // SAFETY: both owned handles are alive, no raw handle escapes.
        if unsafe{AssignProcessToJobObject(self.0.as_raw_handle(),child.as_raw_handle())}==0 {Err(())}else{Ok(())}
    }
}
