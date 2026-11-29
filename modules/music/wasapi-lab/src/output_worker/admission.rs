//! One managed playback session per admission domain, including native cleanup.
mod guarded;
use std::sync::{Arc, OnceLock, atomic::{AtomicBool, Ordering}};

#[derive(Default)]
pub struct SessionAdmission {
    busy: Arc<AtomicBool>,
}

pub(crate) struct Reservation { busy:Arc<AtomicBool>, _guard:Option<Arc<dyn Send + Sync>> }
pub(crate) type Lease = Arc<Reservation>;

impl Drop for Reservation {
    fn drop(&mut self) {
        self.busy.store(false, Ordering::Release);
    }
}

impl SessionAdmission {
    /// All native OutputWorker::spawn_local calls use this same process slot.
    pub fn global() -> &'static Self {
        static GLOBAL: OnceLock<SessionAdmission> = OnceLock::new();
        GLOBAL.get_or_init(Self::default)
    }

    /// Advisory only; admission is decided by the atomic reservation.
    pub fn is_busy(&self) -> bool {
        self.busy.load(Ordering::Acquire)
    }
}
