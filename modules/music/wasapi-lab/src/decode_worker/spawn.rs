use super::{Control, DecodeWorker, Source, SourceError, WorkerError, PACKET_SLOTS, producer};
use crate::{output_worker::admission::Lease, pump::MAX_PACKET_BYTES};
use akula_music::playback::Ticket;
use std::{sync::{Arc, mpsc}, thread};

impl DecodeWorker {
    pub fn spawn<S: Source + 'static>(
        ticket: Ticket, factory: impl FnOnce() -> Result<S, SourceError> + Send + 'static,
    ) -> Result<Self, WorkerError> {
        Self::spawn_inner(ticket, factory, None)
    }

    pub(crate) fn spawn_inner<S: Source + 'static>(
        ticket: Ticket, factory: impl FnOnce() -> Result<S, SourceError> + Send + 'static,
        lease: Option<Lease>,
    ) -> Result<Self, WorkerError> {
        if ticket.session() == 0 {
            return Err(WorkerError::InvalidTicket);
        }
        let (recycle, free) = mpsc::sync_channel(PACKET_SLOTS);
        let (outgoing, incoming) = mpsc::sync_channel(PACKET_SLOTS + 2);
        // Preallocate only once; ownership moves, never duplicates.
        for _ in 0..PACKET_SLOTS {
            let count = MAX_PACKET_BYTES / 2;
            let mut samples = Vec::new();
            samples.try_reserve_exact(count).map_err(|_| WorkerError::Allocation)?;
            samples.resize(count, 0);
            recycle.try_send(samples).map_err(|_| WorkerError::Protocol)?;
        }
        let control = Arc::new(Control::default());
        let owned_control = Arc::clone(&control);
        let thread_lease = lease.clone();
        let handle = thread::Builder::new().name("akula-music-decode".into())
            .spawn(move || { let _lease = thread_lease; producer::run(factory, owned_control, free, outgoing); })
            .map_err(|_| WorkerError::Spawn)?;
        Ok(Self {
            ticket, format: None, incoming, recycle, pending: None,
            terminal: None, control, handle: Some(handle), _lease: lease,
        })
    }
}
