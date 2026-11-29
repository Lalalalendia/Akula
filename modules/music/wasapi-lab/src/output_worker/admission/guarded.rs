use super::{SessionAdmission, Lease, Reservation};
use super::super::{Device, DeviceFault, OutputWorker, PlaybackError};
use crate::decode_worker::{DecodeWorker, Source, SourceError};
use akula_music::playback::{Ticket, pcm::Format};
use std::sync::{Arc, atomic::Ordering};

impl SessionAdmission {
    fn reserve(&self, guard: Option<Arc<dyn Send + Sync>>) -> Result<Lease, PlaybackError> {
        self.busy.compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
            .map_err(|_| PlaybackError::Busy)?;
        Ok(Arc::new(Reservation { busy:self.busy.clone(), _guard:guard }))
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
        self.spawn_recoverable_guarded(load,None,source,open,reopen,replace)
    }

    /// Retain the supplied external lifetime guard in every resource owner.
    /// The guard outlives a dropped UI handle and a surviving decoder.
    pub fn spawn_recoverable_guarded<D, S, R>(
        &self, load: Ticket, guard: Option<Arc<dyn Send + Sync>>,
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
        let lease = self.reserve(guard)?;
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
