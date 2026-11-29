use super::{publish, IDLE};
use crate::decode_worker::DecodeWorker;
use crate::output_worker::{Command, Device, OutputPhase, PlaybackError, SeekFactory, Snapshot, session::Session};
use akula_music::playback::Ticket;
use std::sync::{Mutex, atomic::{AtomicBool, Ordering}, mpsc::{Receiver, TryRecvError}};
use std::{thread, time::Duration};

mod commands;
const ACTIVE: Duration = Duration::from_millis(5);

pub(super) fn play<D: Device>(session: &mut Session<D>, decoder: &mut Option<DecodeWorker>,
    replace: &mut Option<SeekFactory>, receive: &Receiver<Command>,
    stop: &AtomicBool, status: &Mutex<Snapshot>) -> (OutputPhase, Option<Ticket>)
{
    loop {
        if stop.load(Ordering::Acquire) { return (OutputPhase::Stopped, None); }
        match receive.try_recv() {
            Ok(command) => {
                if let Err(e) = commands::apply(session, decoder, command) {
                    return (OutputPhase::Failed(e), Some(command.ticket));
                }
            }
            Err(TryRecvError::Disconnected) => return (OutputPhase::Stopped, None),
            Err(TryRecvError::Empty) => {}
        }
        if stop.load(Ordering::Acquire) { return (OutputPhase::Stopped, None); }
        if let Err(e) = session.reap_lost(decoder).and_then(|_| session.advance_seek(decoder, replace)) {
            return (OutputPhase::Failed(e), None);
        }
        if session.active() {
            let Some(worker) = decoder.as_mut() else {
                return (OutputPhase::Failed(PlaybackError::Protocol), None);
            };
            match session.step(worker) {
                Ok(true) => return (OutputPhase::Ended, None),
                Ok(false) => {}
                Err(e) => {
                    if let Err(error) = session.recover_loss(decoder, None, e) {
                        return (OutputPhase::Failed(error), None);
                    }
                }
            }
        }
        publish(status, session.snapshot);
        thread::park_timeout(if session.active() { ACTIVE } else { IDLE });
    }
}
