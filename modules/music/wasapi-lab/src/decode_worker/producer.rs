use super::{Control, Message, Packet, Source, SourceError, SourceRead};
use crate::pump::MAX_PACKET_BYTES;
use std::sync::{Arc, atomic::Ordering, mpsc::{Receiver, SyncSender, TryRecvError}};
use std::thread;
use std::time::Duration;

const IDLE: Duration = Duration::from_millis(10);
const MAX_EMPTY_READS: usize = 500;

pub(super) fn run<S: Source>(
    factory: impl FnOnce() -> Result<S, SourceError>,
    control: Arc<Control>,
    free: Receiver<Vec<i16>>,
    outgoing: SyncSender<Message>,
) {
    if control.cancel.load(Ordering::Acquire) {
        return;
    }
    let mut source = match factory() {
        Ok(source) => source,
        Err(e) => { let _ = outgoing.try_send(Message::Failed(e)); return; }
    };
    if control.cancel.load(Ordering::Acquire) {
        return;
    }
    let format = source.format();
    let channels = format.channels();
    let frames = (format.rate() as usize).div_ceil(50)
        .min(MAX_PACKET_BYTES / (channels * 2));
    let count = frames * channels;
    if outgoing.try_send(Message::Ready(format)).is_err() {
        return;
    }
    let mut held = None;
    let mut empty_reads = 0;
    loop {
        if control.cancel.load(Ordering::Acquire) {
            return;
        }
        if control.paused.load(Ordering::Acquire) {
            thread::park_timeout(IDLE);
            continue;
        }
        let mut samples = match held.take() {
            Some(samples) => samples,
            None => match free.try_recv() {
                Ok(samples) => samples,
                Err(TryRecvError::Empty) => { thread::park_timeout(IDLE); continue; }
                Err(TryRecvError::Disconnected) => return,
            },
        };
        // One synchronous source read; no shared lock is held during I/O.
        let result = source.read(&mut samples[..count]);
        if control.cancel.load(Ordering::Acquire) {
            return;
        }
        match result {
            Ok(SourceRead::Frames(n)) if n > 0 && n <= frames => {
                empty_reads = 0;
                let packet = Packet { samples, start: 0, end: n * channels };
                // Ready + four owned packets + terminal fits the channel.
                // Full is impossible if the ownership invariant holds.
                if outgoing.try_send(Message::Packet(packet)).is_err() {
                    return;
                }
            }
            Ok(SourceRead::NoProgress) => {
                empty_reads += 1;
                if empty_reads >= MAX_EMPTY_READS {
                    let _ = outgoing.try_send(Message::Failed(SourceError::NoProgress));
                    return;
                }
                held = Some(samples);
                thread::park_timeout(IDLE);
            }
            Ok(SourceRead::End) => { let _ = outgoing.try_send(Message::End); return; }
            Ok(SourceRead::Frames(_)) => {
                let _ = outgoing.try_send(Message::Failed(SourceError::Protocol));
                return;
            }
            Err(e) => { let _ = outgoing.try_send(Message::Failed(e)); return; }
        }
    }
}
