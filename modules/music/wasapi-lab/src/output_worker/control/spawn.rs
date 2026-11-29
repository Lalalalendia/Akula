use super::super::{DecodeWorker, Device, DeviceFault, Format, OutputWorker,
    PlaybackError, SeekFactory, Snapshot, Ticket, WorkerError, COMMAND_SLOTS, run, endpoint::Reopen, admission::Lease};
use std::sync::{Arc, Mutex, atomic::AtomicBool, mpsc};
use std::thread;

impl OutputWorker {
    /// Factory is called on the output owner; Device itself may be !Send.
    pub fn spawn<D: Device + 'static>(
        load: Ticket, decoder: DecodeWorker,
        open: impl FnOnce(Format, Ticket) -> Result<D, DeviceFault> + Send + 'static,
    ) -> Result<Self, PlaybackError> {
        Self::spawn_inner(load, decoder, open, None, None, None)
    }

    /// The replacement factory may only spawn a new decoder owner, not perform
    /// blocking source I/O on the output thread. Called after old join/drop.
    pub fn spawn_seekable<D: Device + 'static>(
        load: Ticket, decoder: DecodeWorker,
        open: impl FnOnce(Format, Ticket) -> Result<D, DeviceFault> + Send + 'static,
        replace: impl FnMut(Ticket, u64) -> Result<DecodeWorker, WorkerError> + Send + 'static,
    ) -> Result<Self, PlaybackError> {
        Self::spawn_inner(load, decoder, open, Some(Box::new(replace)), None, None)
    }

    /// Recovery is explicit: the host sends a fresh Seek after DeviceLost.
    /// Reopen and initial open run on the same output owner, not the UI.
    pub fn spawn_recoverable<D: Device + 'static>(
        load: Ticket, decoder: DecodeWorker,
        open: impl FnOnce(Format, Ticket) -> Result<D, DeviceFault> + Send + 'static,
        reopen: impl FnMut(Format, Ticket) -> Result<D, DeviceFault> + Send + 'static,
        replace: impl FnMut(Ticket, u64) -> Result<DecodeWorker, WorkerError> + Send + 'static,
    ) -> Result<Self, PlaybackError> {
        Self::spawn_inner(load, decoder, open, Some(Box::new(replace)), Some(Box::new(reopen)), None)
    }

    pub(in crate::output_worker) fn spawn_inner<D: Device + 'static>(
        load: Ticket, decoder: DecodeWorker,
        open: impl FnOnce(Format, Ticket) -> Result<D, DeviceFault> + Send + 'static,
        replace: Option<SeekFactory>, reopen: Option<Reopen<D>>, lease: Option<Lease>,
    ) -> Result<Self, PlaybackError> {
        if load.session() == 0 || load.session() != load.revision() {
            return Err(PlaybackError::InvalidTicket);
        }
        let seekable = replace.is_some();
        let (commands, receive) = mpsc::sync_channel(COMMAND_SLOTS);
        let stopped = Arc::new(AtomicBool::new(false));
        let status = Arc::new(Mutex::new(Snapshot::loading(load)));
        let (stop, published) = (stopped.clone(), status.clone());
        let handle = thread::Builder::new().name("akula-music-output".into())
            .spawn(move || { let _lease = lease; run::run(load, decoder, open, replace, reopen, receive, stop, published); })
            .map_err(|_| PlaybackError::Spawn)?;
        Ok(Self { load, seekable, commands, stopped, status, handle: Some(handle) })
    }
}
