use super::{Backend,ExternalWorker,Fault,WorkerError};
use crate::external::{Control,MediaStatus,ProbeError,native::Probe};
use std::sync::atomic::{AtomicBool,Ordering};

static BUSY:AtomicBool=AtomicBool::new(false);
struct Lease;
impl Drop for Lease {fn drop(&mut self){BUSY.store(false,Ordering::Release);}}
struct Native {probe:Probe,_lease:Lease}

fn fault(e:Box<dyn std::error::Error>)->Fault {
    e.downcast_ref::<ProbeError>().copied().map(Fault::Contract).unwrap_or(Fault::Native)
}
impl Backend for Native {
    fn list(&mut self)->Result<Vec<String>,Fault>{self.probe.list().map_err(fault)}
    fn select(&mut self,index:usize)->Result<MediaStatus,Fault>{self.probe.select(index).map_err(fault)}
    fn status(&mut self)->Result<MediaStatus,Fault>{self.probe.status().map_err(fault)}
    fn control(&mut self,command:Control)->Result<bool,Fault>{self.probe.request(command).map_err(fault)}
    fn clear(&mut self){self.probe.unselect();}
}
impl ExternalWorker {
    /// One managed native control owner per process, including blocked
    /// calls after handle drop. Raw diagnostic Probe remains unguarded.
    pub fn start_native()->Result<Self,WorkerError>{
        BUSY.compare_exchange(false,true,Ordering::AcqRel,Ordering::Acquire)
            .map_err(|_|WorkerError::Busy)?;
        let lease=Lease;
        Self::spawn(move||Ok(Native{probe:Probe::open().map_err(fault)?,_lease:lease}))
    }
}
