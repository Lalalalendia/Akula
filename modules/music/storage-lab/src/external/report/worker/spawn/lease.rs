use super::ReaderError;
use std::sync::atomic::{AtomicBool,Ordering};

static EXCLUSIVE:AtomicBool=AtomicBool::new(false);
pub(super) struct Lease;
impl Lease {
    pub(super) fn acquire()->Result<Self,ReaderError> {
        EXCLUSIVE.compare_exchange(false,true,Ordering::AcqRel,Ordering::Acquire)
            .map(|_|Self).map_err(|_|ReaderError::Busy)
    }
}
impl Drop for Lease {
    fn drop(&mut self){EXCLUSIVE.store(false,Ordering::Release);}
}
