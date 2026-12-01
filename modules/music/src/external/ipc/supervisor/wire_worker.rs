use super::{Answer, Completed, Event, Operation, Work};
use super::super::client::{Client, ClientError};
use std::{
    io::{self, Read, Write},
    sync::{Arc, atomic::{AtomicBool, Ordering}, mpsc::{Receiver, SyncSender}},
};

pub(super) fn commands<R: Read, W: Write>(
    reader: R, writer: W, receive: Receiver<Work>, send: SyncSender<Event>, stop: Arc<AtomicBool>,
) {
    if stop.load(Ordering::Acquire) { return; }
    let mut client = match Client::connect(reader, writer) {
        Ok(client) => client,
        Err(_) => { let _ = send.try_send(Event::Connected(false)); return; }
    };
    if send.try_send(Event::Connected(true)).is_err() { return; }
    while let Ok(work) = receive.recv() {
        if stop.load(Ordering::Acquire) || std::time::Instant::now() >= work.deadline { break; }
        let result = execute(&mut client, work.operation);
        let closed = client.is_closed();
        if stop.load(Ordering::Acquire) { break; }
        if send.try_send(Event::Done(Completed { ticket: work.ticket, result }, closed)).is_err() || closed { break; }
    }
}
fn execute<R: Read, W: Write>(client: &mut Client<R, W>, op: Operation) -> Result<Answer, ClientError> {
    Ok(match op {
        Operation::List => { let (rev, names) = client.list()?; Answer::Listed(rev, names) }
        Operation::Select { listing, index } => { let (rev, status) = client.select(listing, index)?; Answer::Selected(rev, status) }
        Operation::Confirm { selection } => { client.confirm(selection)?; Answer::Confirmed }
        Operation::Status { selection } => Answer::Status(client.status(selection)?),
        Operation::Control { selection, command } => Answer::Accepted(client.control(selection, command)?),
        Operation::Clear { selection } => { client.clear(selection)?; Answer::Cleared }
        Operation::Mixer(command)=>{let (revision,answer)=client.mixer(command)?;Answer::Mixer(revision,answer)}
    })
}
/// Drain independently of stdout; retain no diagnostic content. An unexpected
/// flood or read failure is terminal instead of growing a log or blocking IPC.
pub(super) fn diagnostics(mut reader: impl Read, send: SyncSender<Event>) {
    const LIMIT: usize = 64 * 1024;
    let mut total = 0usize;
    let mut buffer = [0u8; 4096];
    loop {
        match reader.read(&mut buffer) {
            Ok(0) => return,
            Ok(n) => {
                total += n;
                if total > LIMIT { break; }
            }
            Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
            Err(e) if e.kind() == io::ErrorKind::BrokenPipe => return,
            Err(_) => break,
        }
    }
    let _ = send.try_send(Event::DiagnosticFault);
}
