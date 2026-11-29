//! One managed playback session per admission domain, including native cleanup.
use super::{Device, DeviceFault, OutputWorker, PlaybackError};
use crate::decode_worker::{DecodeWorker, Source, SourceError};
use akula_music::playback::{Ticket, pcm::Format};
use std::sync::{Arc, OnceLock, atomic::{AtomicBool, Ordering}};

#[derive(Default)]
pub struct SessionAdmission {
    busy: Arc<AtomicBool>,
}

pub(crate) struct Reservation(Arc<AtomicBool>);
pub(crate) type Lease = Arc<Reservation>;

impl Drop for Reservation {
    fn drop(&mut self) {
        self.0.store(false, Ordering::Release);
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

    fn reserve(&self) -> Result<Lease, PlaybackError> {
        self.busy.compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
            .map_err(|_| PlaybackError::Busy)?;
        Ok(Arc::new(Reservation(self.busy.clone())))
    }

    /// Reserve before starting either owner or allocating PCM packet pools.
    /// Source factories run only on decoder owners. Every replacement shares
    /// the same reservation; the caller must use a fresh reducer load ticket.
    /// Raw lab worker constructors remain unguarded for isolated unit tests.
    pub fn spawn_recoverable<D, S, R>(
        &self, load: Ticket,
        source: impl FnOnce() -> Result<S, SourceError> + Send + 'static,
        open: impl FnOnce(Format, Ticket) -> Result<D, DeviceFault> + Send + 'static,
        reopen: impl FnMut(Format, Ticket) -> Result<D, DeviceFault> + Send + 'static,
        replace: impl Fn(Ticket, u64) -> Result<R, SourceError> + Send + Sync + 'static,
    ) -> Result<OutputWorker, PlaybackError>
    where D: Device + 'static, S: Source + 'static, R: Source + 'static
    {
        if load.session() == 0 || load.session() != load.revision() {
            return Err(PlaybackError::InvalidTicket);
        }
        let lease = self.reserve()?;
        let decoder = DecodeWorker::spawn_inner(load, source, Some(lease.clone()))?;
        let replacement_lease = lease.clone();
        let replace = Arc::new(replace);
        let factory = move |ticket, ms| {
            let source = replace.clone();
            DecodeWorker::spawn_inner(ticket, move || source(ticket, ms), Some(replacement_lease.clone()))
        };
        OutputWorker::spawn_inner(load, decoder, open, Some(Box::new(factory)),
            Some(Box::new(reopen)), Some(lease))
    }
}
