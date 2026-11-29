use super::{Command, Device, DeviceFault, OutputPhase, PlaybackError, Snapshot, session::Session};
use crate::decode_worker::DecodeWorker;
use akula_music::playback::{Ticket, pcm::Format};
use std::sync::{Arc, Mutex, atomic::{AtomicBool, Ordering}, mpsc::{Receiver, TryRecvError}};
use std::{thread, time::Duration};

const ACTIVE: Duration = Duration::from_millis(5);
const IDLE: Duration = Duration::from_millis(20);

fn publish(status: &Mutex<Snapshot>, value: Snapshot) {
    // Only a copy while holding the lock; no file/COM/decoder work under it.
    *status.lock().unwrap_or_else(|e| e.into_inner()) = value;
}

pub(super) fn run<D: Device>(
    load: Ticket, mut decoder: DecodeWorker,
    open: impl FnOnce(Format, Ticket) -> Result<D, DeviceFault>,
    receive: Receiver<Command>, stop: Arc<AtomicBool>, status: Arc<Mutex<Snapshot>>,
) {
    let mut snapshot = Snapshot::loading(load);
    let initial = loop {
        if stop.load(Ordering::Acquire) { break Ok(None); }
        match decoder.ready(load) {
            Ok(Some(format)) => {
                if let Err(e) = decoder.set_paused(load, true) { break Err(e.into()); }
                if stop.load(Ordering::Acquire) { break Ok(None); }
                break open(format, load).map_err(PlaybackError::from)
                    .and_then(|device| Session::new(load, format, device)).map(Some);
            }
            Ok(None) => thread::park_timeout(IDLE),
            Err(e) => break Err(e.into()),
        }
    };
    let terminal = match initial {
        Ok(Some(mut session)) => {
            publish(&status, session.snapshot);
            let mut phase = loop {
                if stop.load(Ordering::Acquire) { break OutputPhase::Stopped; }
                match receive.try_recv() {
                    Ok(command) => {
                        if let Err(e) = session.command(&mut decoder, command) {
                            break OutputPhase::Failed(e);
                        }
                    }
                    Err(TryRecvError::Disconnected) => break OutputPhase::Stopped,
                    Err(TryRecvError::Empty) => {}
                }
                if stop.load(Ordering::Acquire) { break OutputPhase::Stopped; }
                match session.step(&mut decoder) {
                    Ok(true) => break OutputPhase::Ended,
                    Ok(false) => {}
                    Err(e) => break OutputPhase::Failed(e),
                }
                publish(&status, session.snapshot);
                thread::park_timeout(if session.active() { ACTIVE } else { IDLE });
            };
            decoder.cancel();
            if let Err(e) = session.finish() {
                if !matches!(phase, OutputPhase::Failed(_)) {
                    phase = OutputPhase::Failed(e);
                }
            }
            snapshot = session.snapshot;
            drop(session); // Release device before waiting for a blocked decoder.
            phase
        }
        Ok(None) => OutputPhase::Stopped,
        Err(e) => OutputPhase::Failed(e),
    };
    stop.store(true, Ordering::Release);
    decoder.cancel();
    snapshot.phase = terminal;
    publish(&status, snapshot);
    loop {
        match decoder.join_finished() {
            Ok(true) => { snapshot.cleaned = true; break; }
            Ok(false) => thread::park_timeout(IDLE),
            Err(e) => { snapshot.phase = OutputPhase::Failed(e.into()); break; }
        }
    }
    publish(&status, snapshot);
}
