use super::{Command, Device, DeviceFault, OutputPhase, PlaybackError, SeekFactory, Snapshot, session::Session, endpoint::{Endpoint, Reopen}};
mod active;
use crate::decode_worker::DecodeWorker;
use akula_music::playback::{Ticket, pcm::Format};
use std::sync::{Arc, Mutex, atomic::{AtomicBool, Ordering}, mpsc::Receiver};
use std::{thread, time::Duration};

const IDLE: Duration = Duration::from_millis(20);

fn publish(status: &Mutex<Snapshot>, value: Snapshot) {
    // Only a copy while holding the lock; no file/COM/decoder work under it.
    *status.lock().unwrap_or_else(|e| e.into_inner()) = value;
}

pub(super) fn run<D: Device>(
    load: Ticket, mut decoder: DecodeWorker,
    open: impl FnOnce(Format, Ticket) -> Result<D, DeviceFault>,
    mut replace: Option<SeekFactory>, reopen: Option<Reopen<D>>, receive: Receiver<Command>, stop: Arc<AtomicBool>, status: Arc<Mutex<Snapshot>>,
) {
    let mut snapshot = Snapshot::loading(load);
    let initial = loop {
        if stop.load(Ordering::Acquire) { break Ok(None); }
        match decoder.ready(load) {
            Ok(Some(format)) => {
                if let Err(e) = decoder.set_paused(load, true) { break Err(e.into()); }
                if stop.load(Ordering::Acquire) { break Ok(None); }
                break open(format, load).map_err(PlaybackError::from)
                    .and_then(|device| Session::new(load, format, Endpoint::new(device, reopen, load, format))).map(Some);
            }
            Ok(None) => thread::park_timeout(IDLE),
            Err(e) => break Err(e.into()),
        }
    };
    let mut decoder = Some(decoder);
    let terminal = match initial {
        Ok(Some(mut session)) => {
            publish(&status, session.snapshot);
            let (mut phase, failed_ticket) = active::play(&mut session, &mut decoder, &mut replace, &receive, &stop, &status);
            if let Some(worker) = &decoder { worker.cancel(); }
            if let Err(e) = session.finish() {
                if !matches!(phase, OutputPhase::Failed(_)) {
                    phase = OutputPhase::Failed(e);
                }
            }
            snapshot = session.snapshot;
            // Publish the failed command revision only after old-ticket settlement.
            if let Some(ticket) = failed_ticket { snapshot.ticket = ticket; }
            drop(session);
            phase
        }
        Ok(None) => OutputPhase::Stopped,
        Err(e) => OutputPhase::Failed(e),
    };
    stop.store(true, Ordering::Release);
    if let Some(worker) = &decoder { worker.cancel(); }
    snapshot.phase = terminal;
    publish(&status, snapshot);
    loop {
        let joined = decoder.as_mut().map_or(Ok(true), DecodeWorker::join_finished);
        match joined {
            Ok(true) => { drop(decoder.take()); snapshot.cleaned = true; break; }
            Ok(false) => thread::park_timeout(IDLE),
            Err(e) => { snapshot.phase = OutputPhase::Failed(e.into()); break; }
        }
    }
    publish(&status, snapshot);
}
