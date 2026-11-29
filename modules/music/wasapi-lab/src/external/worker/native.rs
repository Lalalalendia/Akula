use super::{Backend,ExternalWorker,Fault,WorkerError};
mod backend;
use backend::{Lease,Native};

pub(super) fn open_service()->Result<impl Backend,Fault> {
    Native::open(Lease::acquire().map_err(|_|Fault::Native)?)
}
impl ExternalWorker {
    /// Reserve the same process-wide native owner before spawning.
    pub fn start_native()->Result<Self,WorkerError>{
        let lease=Lease::acquire()?;
        Self::spawn(move||Native::open(lease))
    }
}
