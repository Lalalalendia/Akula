use super::{DecodeWorker, Feed, Message, WorkerError};
use crate::pump::Pump;
use akula_music::playback::{Ticket, pcm::Format};
use std::sync::mpsc::{TryRecvError, TrySendError};

impl DecodeWorker {
    /// Nonblocking handshake; the caller builds the output Pump using this format.
    pub fn ready(&mut self, ticket: Ticket) -> Result<Option<Format>, WorkerError> {
        self.check(ticket)?;
        if let Some(result) = self.terminal {
            result?;
        }
        if let Some(format) = self.format {
            return Ok(Some(format));
        }
        match self.incoming.try_recv() {
            Ok(Message::Ready(format)) => { self.format = Some(format); Ok(Some(format)) }
            Ok(Message::Failed(e)) => self.fail(WorkerError::Source(e)),
            Err(TryRecvError::Empty) => Ok(None),
            Err(TryRecvError::Disconnected) => self.fail(WorkerError::Disconnected),
            _ => self.fail(WorkerError::Protocol),
        }
    }

    /// At most one received packet and one partial push per call. A full ring
    /// keeps the exact suffix in pending, with ownership of that pool slot.
    /// Source End is distinct from device drain; source failure is not EOF.
    pub fn feed(&mut self, ticket: Ticket, pump: &mut Pump) -> Result<Feed, WorkerError> {
        self.check(ticket)?;
        let format = self.format.ok_or(WorkerError::NotReady)?;
        if format != pump.format() {
            return Err(WorkerError::FormatMismatch);
        }
        if let Some(result) = self.terminal {
            result?;
            pump.end_input(ticket).map_err(WorkerError::Pump)?;
            return Ok(Feed::End);
        }
        if self.pending.is_none() {
            match self.incoming.try_recv() {
                Ok(Message::Packet(packet)) => self.pending = Some(packet),
                Ok(Message::End) => {
                    self.terminal = Some(Ok(()));
                    pump.end_input(ticket).map_err(WorkerError::Pump)?;
                    return Ok(Feed::End);
                }
                Ok(Message::Failed(e)) => return self.fail(WorkerError::Source(e)),
                Err(TryRecvError::Empty) => return Ok(Feed::Waiting),
                Err(TryRecvError::Disconnected) => return self.fail(WorkerError::Disconnected),
                _ => return self.fail(WorkerError::Protocol),
            }
        }
        let packet = self.pending.as_mut().expect("packet available");
        let frames = pump.push(ticket, &packet.samples[packet.start..packet.end])
            .map_err(WorkerError::Pump)?;
        if frames == 0 {
            return Ok(Feed::Blocked);
        }
        packet.start += frames * format.channels();
        if packet.start == packet.end {
            let packet = self.pending.take().expect("finished packet");
            match self.recycle.try_send(packet.samples) {
                Ok(()) | Err(TrySendError::Disconnected(_)) => self.wake(),
                Err(TrySendError::Full(_)) => return self.fail(WorkerError::Protocol),
            }
        }
        Ok(Feed::Accepted(frames))
    }

    fn fail<T>(&mut self, error: WorkerError) -> Result<T, WorkerError> {
        self.terminal = Some(Err(error));
        Err(error)
    }
}
