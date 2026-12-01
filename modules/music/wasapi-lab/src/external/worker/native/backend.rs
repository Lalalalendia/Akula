use super::super::{Backend,Fault,WorkerError};
use crate::external::{Control,MediaStatus,ProbeError,native::Probe};
use std::sync::atomic::{AtomicBool,Ordering};

static BUSY:AtomicBool=AtomicBool::new(false);
pub(super) struct Lease;
impl Lease {
    pub(super) fn acquire()->Result<Self,WorkerError> {
        BUSY.compare_exchange(false,true,Ordering::AcqRel,Ordering::Acquire).map_err(|_|WorkerError::Busy)?;
        Ok(Self)
    }
}
impl Drop for Lease {fn drop(&mut self){BUSY.store(false,Ordering::Release);}}
pub(super) struct Native {mixer:crate::volume::Mixer,probe:Probe,_lease:Lease}
impl Native {
    pub(super) fn open(lease:Lease)->Result<Self,Fault> {
        Ok(Self{mixer:Default::default(),probe:Probe::open().map_err(fault)?,_lease:lease})
    }
}

fn fault(e:Box<dyn std::error::Error>)->Fault {
    e.downcast_ref::<ProbeError>().copied().map(Fault::Contract).unwrap_or(Fault::Native)
}
impl Backend for Native {
    fn list(&mut self)->Result<Vec<String>,Fault>{self.probe.list().map_err(fault)}
    fn select(&mut self,index:usize)->Result<MediaStatus,Fault>{self.probe.select(index).map_err(fault)}
    fn status(&mut self)->Result<MediaStatus,Fault>{self.probe.status().map_err(fault)}
    fn control(&mut self,command:Control)->Result<bool,Fault>{self.probe.request(command).map_err(fault)}
    fn clear(&mut self){self.probe.unselect();} fn mixer(&mut self,action:akula_music::volume::channel::Action)->akula_music::volume::channel::Answer{self.mixer.action(action)}
}
