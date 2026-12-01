//! One direct session through the same pinned image, job and admission lease.
use super::{Lease,Session,compiled_identity,pin_current};
use akula_music::direct_ipc::{self,Command,Source,Status};
use std::{fs::File,io::{self,Read},os::windows::io::{AsRawHandle,RawHandle},
    path::Path,sync::atomic::{AtomicBool,Ordering},thread,time::{Duration,Instant}};

#[link(name="kernel32")]
unsafe extern "system"{
    fn PeekNamedPipe(pipe:RawHandle,buffer:*mut std::ffi::c_void,size:u32,
        read:*mut u32,available:*mut u32,left:*mut u32)->i32;
}
pub(crate) struct DirectSession{
    session:Session, input:File, output:File, _diagnostics:File, _lease:Lease,
}
impl DirectSession{
    /// Called only on the background owner, after an explicit track selection.
    pub(crate) fn open(path:&Path,duration_ms:u64,cancel:&AtomicBool)->io::Result<(Self,Status)>{
        let path=path.to_str().ok_or_else(||io::Error::other("invalid local audio path"))?;
        let source=Source{path:path.to_owned(),duration_ms};
        let end=Instant::now()+Duration::from_secs(8);
        let lease=loop{
            if cancel.load(Ordering::Acquire){return Err(io::Error::other("music cancelled"));}
            match Lease::acquire(){Ok(lease)=>break lease,Err(e) if Instant::now()>=end=>return Err(e),
                Err(_)=>thread::sleep(Duration::from_millis(50))}
        };
        let bound=compiled_identity().ok_or_else(||io::Error::other("missing music binding"))?;
        let mut session=Session::launch(pin_current(bound)?)?;
        let pipes=session.take_pipes()?;
        let mut owner=Self{session,input:pipes.input,output:pipes.output,_diagnostics:pipes.diagnostics,_lease:lease};
        direct_ipc::write_source(&mut owner.input,&source)?;
        let status=owner.read(cancel)?;
        Ok((owner,status))
    }
    pub(crate) fn command(&mut self,command:Command,cancel:&AtomicBool)->io::Result<Status>{
        if cancel.load(Ordering::Acquire){return Err(io::Error::other("music cancelled"));}
        direct_ipc::write_command(&mut self.input,command)?;
        self.read(cancel)
    }
    fn read(&mut self,cancel:&AtomicBool)->io::Result<Status>{
        let deadline=Instant::now()+Duration::from_secs(6);
        loop{
            if cancel.load(Ordering::Acquire)||Instant::now()>=deadline{
                return Err(io::Error::other("direct music timeout or cancellation"));
            }
            let mut available=0;
            // SAFETY: this is the owned live output pipe; only its byte count is queried.
            let ok=unsafe{PeekNamedPipe(self.output.as_raw_handle(),std::ptr::null_mut(),0,
                std::ptr::null_mut(),&mut available,std::ptr::null_mut())};
            if ok==0{return Err(io::Error::last_os_error());}
            if available as usize>=direct_ipc::STATUS_BYTES{
                let mut bytes=[0;direct_ipc::STATUS_BYTES];
                self.output.read_exact(&mut bytes)?;
                return direct_ipc::decode_status(bytes);
            }
            if self.session.wait(0)?.is_some(){return Err(io::Error::other("music helper exited"));}
            thread::sleep(Duration::from_millis(10));
        }
    }
}
impl Drop for DirectSession{
    fn drop(&mut self){let _=self.session.cancel();}
}
