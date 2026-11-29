use super::{publish, IDLE};
use crate::decode_worker::DecodeWorker;
use crate::output_worker::{Action, Command, Device, OutputPhase, PlaybackError, SeekFactory, Snapshot, session::Session};
use akula_music::playback::Ticket;
use std::sync::{Mutex, atomic::{AtomicBool, Ordering}, mpsc::{Receiver, TryRecvError}};
use std::{thread, time::Duration};

const ACTIVE: Duration = Duration::from_millis(5);

pub(super) fn play<D: Device>(session: &mut Session<D>, decoder: &mut Option<DecodeWorker>,
    replace: &mut Option<SeekFactory>, receive: &Receiver<Command>,
    stop: &AtomicBool, status: &Mutex<Snapshot>) -> (OutputPhase, Option<Ticket>)
{
    loop {
        if stop.load(Ordering::Acquire) { return (OutputPhase::Stopped, None); }
        match receive.try_recv() {
            Ok(command) => {
                let current = session.snapshot.ticket;
                if command.ticket.revision() > current.revision()
                    && command.ticket.owner() == current.owner()
                    && command.ticket.session() == current.session()
                {
                    let result = match command.action {
                        Action::Pause(paused) => decoder.as_mut().ok_or(PlaybackError::Protocol)
                            .and_then(|worker| session.pause_command(worker, command.ticket, paused)),
                        Action::Seek(position) => session.begin_seek(decoder, command.ticket, position),
                    };
                    if let Err(e) = result { return (OutputPhase::Failed(e), Some(command.ticket)); }
                }
            }
            Err(TryRecvError::Disconnected) => return (OutputPhase::Stopped, None),
            Err(TryRecvError::Empty) => {}
        }
        if stop.load(Ordering::Acquire) { return (OutputPhase::Stopped, None); }
        if let Err(e) = session.advance_seek(decoder, replace) {
            return (OutputPhase::Failed(e), None);
        }
        if session.active() {
            let Some(worker) = decoder.as_mut() else {
                return (OutputPhase::Failed(PlaybackError::Protocol), None);
            };
            match session.step(worker) {
                Ok(true) => return (OutputPhase::Ended, None),
                Ok(false) => {}
                Err(e) => return (OutputPhase::Failed(e), None),
            }
        }
        publish(status, session.snapshot);
        thread::park_timeout(if session.active() { ACTIVE } else { IDLE });
    }
}
