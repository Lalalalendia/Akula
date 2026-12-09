//! Native single-track session, independent of GSMTC and any external player.
use crate::output_worker::{OutputPhase, OutputWorker, PlaybackError, Snapshot};
use akula_music::playback::{Effect, Error, Event, Player, Ticket, Track};
use std::num::NonZeroU64;

#[cfg(test)] mod tests;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum DirectError {
    Domain(Error),
    Output(PlaybackError),
    NotReady,
    Protocol,
}
impl From<Error> for DirectError {
    fn from(error: Error) -> Self { Self::Domain(error) }
}
impl From<PlaybackError> for DirectError {
    fn from(error: PlaybackError) -> Self { Self::Output(error) }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct DirectSnapshot {
    pub output: Snapshot,
    /// Estimated media position, anchored at the acknowledged seek target.
    /// This is not the cumulative listening counter.
    pub position_ms: u64,
    pub pending: bool,
    pub joined: bool,
}

/// The provider must resolve a permitted source before starting this
/// session. One host owner drives poll; no native I/O runs on the UI.
pub struct DirectPlayer {
    player: Player,
    worker: OutputWorker,
    duration_ms: u64,
    last: Option<Snapshot>,
    anchor_ms: u64,
    anchor_listened: u64,
    position_ms: u64,
    stopped: bool,
    failed: Option<DirectError>,
}

impl DirectPlayer {
    pub fn start_with(
        owner: NonZeroU64, track: Track,
        spawn: impl FnOnce(Ticket) -> Result<OutputWorker, PlaybackError>,
    ) -> Result<Self, DirectError> {
        let duration_ms = track.duration_ms();
        let mut player = Player::new(owner);
        let load = player.replace(vec![track], 0)?.ticket();
        let worker = spawn(load)?;
        Ok(Self { player, worker, duration_ms, last: None, anchor_ms: 0,
            anchor_listened: 0, position_ms: 0, stopped: false, failed: None })
    }

    /// Use the already existing Media Foundation / WASAPI native owners.
    /// A caller must explicitly supply a trusted local file and its metadata.
    #[cfg(windows)]
    pub fn start_local(owner: NonZeroU64, track: Track, path: std::path::PathBuf)
        -> Result<Self, DirectError>
    {
        Self::start_with(owner, track, |load| OutputWorker::spawn_local(path, load))
    }

    pub fn stop(&mut self) {
        self.stopped = true;
        self.worker.stop();
    }

    /// Retain the session until native cleanup is confirmed. This is also
    /// available after a sticky coordinator failure.
    pub fn join_finished(&mut self) -> Result<bool, DirectError> {
        if !self.worker.join_finished()? { return Ok(false); }
        match self.worker.snapshot() {
            Some(s) if s.cleaned && terminal(s.phase) => Ok(true),
            _ => Err(DirectError::Protocol),
        }
    }

    fn fail<T>(&mut self, error: DirectError) -> Result<T, DirectError> {
        self.failed = Some(error);
        self.stop();
        Err(error)
    }

    fn dispatch(&mut self, effect: Effect) -> Result<(), DirectError> {
        let result = match effect {
            Effect::SetPaused { ticket, paused } => self.worker.set_paused(ticket, paused),
            Effect::Seek { ticket, position_ms } => self.worker.seek(ticket, position_ms),
            _ => return self.fail(DirectError::Protocol),
        };
        match result {
            Ok(()) => Ok(()),
            Err(error) => self.fail(error.into()),
        }
    }

    fn ready(&self) -> Result<OutputPhase, DirectError> {
        if let Some(error) = self.failed { return Err(error); }
        let s = self.last.ok_or(DirectError::NotReady)?;
        if self.stopped || s.ticket != self.player.ticket() || terminal(s.phase) {
            return Err(DirectError::NotReady);
        }
        Ok(s.phase)
    }

    pub fn set_paused(&mut self, paused: bool) -> Result<(), DirectError> {
        if !matches!(self.ready()?, OutputPhase::Playing | OutputPhase::Paused) {
            return Err(DirectError::NotReady);
        }
        if let Some(effect) = self.player.set_paused(paused)? { self.dispatch(effect)?; }
        Ok(())
    }

    pub fn seek(&mut self, position_ms: u64) -> Result<(), DirectError> {
        if !matches!(self.ready()?, OutputPhase::Playing | OutputPhase::Paused | OutputPhase::DeviceLost) {
            return Err(DirectError::NotReady);
        }
        let effect = self.player.seek(position_ms)?;
        self.dispatch(effect)
    }

    /// Drive acknowledgements only from the actual output owner. Do not
    /// interpret a queued command, decoded bytes or wall time as playback.
    pub fn poll(&mut self) -> Result<Option<DirectSnapshot>, DirectError> {
        if let Some(error) = self.failed { return Err(error); }
        let result = self.poll_inner();
        match result {
            Ok(snapshot) => Ok(snapshot),
            Err(error) => self.fail(error),
        }
    }

    fn poll_inner(&mut self) -> Result<Option<DirectSnapshot>, DirectError> {
        let joined = self.worker.join_finished()?;
        let Some(s) = self.worker.snapshot() else {
            return if joined { Err(DirectError::Protocol) } else { Ok(None) };
        };
        let expected = self.player.ticket();
        validate_snapshot(s,expected,joined)?;
        self.last = Some(s);
        if terminal(s.phase) { self.stopped = true; }
        if s.ticket == expected {
            self.observe_position(s)?;
            if !self.stopped {
                let event = match s.phase {
                    OutputPhase::Ready => Some(Event::Ready),
                    OutputPhase::Seeked { requested_ms } => Some(Event::Seeked { position_ms: requested_ms }),
                    _ => None,
                };
                if let Some(event) = event {
                    let effect = self.player.receive(s.ticket, event)?.ok_or(DirectError::Protocol)?;
                    self.dispatch(effect)?;
                }
            }
        }
        Ok(Some(DirectSnapshot { output: s, position_ms: self.position_ms,
            pending: !terminal(s.phase) && (self.stopped || s.ticket != self.player.ticket()), joined }))
    }

    fn observe_position(&mut self, s: Snapshot) -> Result<(), DirectError> {
        match s.phase {
            OutputPhase::Seeking | OutputPhase::Loading => return Ok(()),
            OutputPhase::Seeked { requested_ms } => {
                self.anchor_ms = requested_ms;
                self.anchor_listened = s.listened_ms;
            }
            _ => {}
        }
        let elapsed = s.listened_ms.checked_sub(self.anchor_listened).ok_or(DirectError::Protocol)?;
        self.position_ms = self.anchor_ms.saturating_add(elapsed).min(self.duration_ms);
        Ok(())
    }
}

fn validate_snapshot(s:Snapshot,expected:Ticket,joined:bool)->Result<(),DirectError> {
    if s.ticket.owner() != expected.owner() || s.ticket.session() != expected.session()
        || s.ticket.revision() > expected.revision()
        || (joined && (!s.cleaned || !terminal(s.phase)))
    {
        return Err(DirectError::Protocol);
    }
    Ok(())
}

fn terminal(phase: OutputPhase) -> bool {
    matches!(phase, OutputPhase::Ended | OutputPhase::Stopped | OutputPhase::Failed(_))
}
