use super::{Completed, Event, Owner, Phase, Transport, Work, wire_worker};
use std::{
    io::{self, Read, Write},
    sync::{Arc, atomic::{AtomicBool, AtomicU8, Ordering}, mpsc::{self, Receiver, SyncSender}},
    thread::{self, JoinHandle}, time::{Duration, Instant},
};

fn next_event(receive: &Receiver<Event>, stop: &AtomicBool, deadline: Option<Instant>) -> Result<Event, Phase> {
    if stop.load(Ordering::Acquire) { return Err(Phase::Closed); }
    let event = match deadline {
        Some(end) => {
            let duration = end.checked_duration_since(Instant::now()).ok_or(Phase::TimedOut)?;
            let event = receive.recv_timeout(duration).map_err(|e| match e {
                mpsc::RecvTimeoutError::Timeout => Phase::TimedOut,
                mpsc::RecvTimeoutError::Disconnected => Phase::Failed,
            })?;
            if Instant::now() >= end { return Err(Phase::TimedOut); }
            event
        }
        None => receive.recv().map_err(|_| Phase::Failed)?,
    };
    if stop.load(Ordering::Acquire) { return Err(Phase::Closed); }
    match event {
        Event::Stop => Err(Phase::Closed),
        Event::DiagnosticFault => Err(Phase::Diagnostics),
        other => Ok(other),
    }
}
fn drive(receive: &Receiver<Event>, commands: &SyncSender<Work>, replies: &SyncSender<Completed>,
    phase: &AtomicU8, stop: &AtomicBool, startup: Instant) -> Result<(), Phase> {
    match next_event(receive, stop, Some(startup))? {
        Event::Connected(true) => phase.store(Phase::Ready.encode(), Ordering::Release),
        _ => return Err(Phase::Failed),
    }
    loop {
        // No idle polling or periodic provider activity.
        let Event::Submit(work) = next_event(receive, stop, None)? else { return Err(Phase::Failed); };
        let (ticket, deadline) = (work.ticket, work.deadline);
        if Instant::now() >= deadline { return Err(Phase::TimedOut); }
        commands.try_send(work).map_err(|_| Phase::Failed)?;
        match next_event(receive, stop, Some(deadline))? {
            Event::Done(reply, closed) if reply.ticket == ticket => {
                replies.try_send(reply).map_err(|_| Phase::Failed)?;
                if closed { return Err(Phase::Failed); }
            }
            _ => return Err(Phase::Failed),
        }
    }
}
fn join_until(thread: JoinHandle<()>, deadline: Instant) -> bool {
    while !thread.is_finished() {
        if Instant::now() >= deadline { return false; }
        thread::sleep(Duration::from_millis(5));
    }
    thread.join().is_ok()
}

pub(super) fn run<O, R, W, D>(
    factory: impl FnOnce() -> io::Result<Transport<O, R, W, D>>,
    receive: Receiver<Event>, send: SyncSender<Event>, replies: SyncSender<Completed>,
    phase: Arc<AtomicU8>, stop: Arc<AtomicBool>, startup: Instant,
) where O: Owner, R: Read + Send + 'static, W: Write + Send + 'static, D: Read + Send + 'static {
    if stop.load(Ordering::Acquire) { phase.store(Phase::Closed.encode(), Ordering::Release); return; }
    let Transport { mut owner, reader, writer, diagnostics } = match factory() {
        Ok(transport) => transport,
        Err(_) => { phase.store(Phase::Failed.encode(), Ordering::Release); return; }
    };
    // A synchronous OS launch/file verification cannot be forcibly interrupted
    // by this portable coordinator; fence its eventual result before any IPC.
    if stop.load(Ordering::Acquire) || Instant::now() >= startup {
        let reason = if stop.load(Ordering::Acquire) { Phase::Closed } else { Phase::TimedOut };
        let final_phase = if owner.cancel().is_ok() { reason } else { Phase::CleanupFailed };
        phase.store(final_phase.encode(), Ordering::Release);
        return;
    }
    let (commands, incoming) = mpsc::sync_channel(1);
    let (events, stopped) = (send.clone(), stop.clone());
    let worker = thread::Builder::new().name("akula-music-ipc".into()).spawn(move ||
        wire_worker::commands(reader, writer, incoming, events, stopped));
    let diagnostics = thread::Builder::new().name("akula-music-diagnostics".into()).spawn(move ||
        wire_worker::diagnostics(diagnostics, send));
    let reason = if worker.is_ok() && diagnostics.is_ok() {
        drive(&receive, &commands, &replies, &phase, &stop, startup).err().unwrap_or(Phase::Closed)
    } else { Phase::Failed };
    // Publish failure immediately, but the coordinator remains responsible for
    // cancellation and joining; callers must never reuse this connection.
    phase.store(if reason == Phase::Closed { Phase::Closing } else { reason }.encode(), Ordering::Release);
    stop.store(true, Ordering::Release);
    drop(commands);
    // No new commands are admitted after drive returns; kill wakes blocked
    // reads/writes. Owner must prove bounded cancellation in platform tests.
    let killed = owner.cancel().is_ok();
    let deadline = Instant::now() + Duration::from_secs(2);
    let joined_worker = worker.map(|h| join_until(h, deadline)).unwrap_or(true);
    let joined_diagnostics = diagnostics.map(|h| join_until(h, deadline)).unwrap_or(true);
    let final_phase = if killed && joined_worker && joined_diagnostics { reason } else { Phase::CleanupFailed };
    phase.store(final_phase.encode(), Ordering::Release);
}
