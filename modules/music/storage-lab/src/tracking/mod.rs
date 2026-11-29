//! Host-side bridge; the audio owner has no SQLite dependency.
//! Drive tick regularly on a single host owner and retain it through cleanup.
mod tick;
#[cfg(windows)] mod local;

use crate::{FrameProgress, FrameReceipt, StoredOutcome, valid_text};
use crate::writer::FrameWriter;
use akula_music::playback::{Ticket, Track};
use akula_music_wasapi_lab::output_worker::{OutputWorker, OutputPhase, PlaybackError, Snapshot};
use std::path::PathBuf;

pub struct HistorySession {
    pub account: String,
    pub id: String,
    pub load: Ticket,
    pub track: Track,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum TrackingError {
    InvalidSession,
    NotReady,
    Output(PlaybackError),
    Storage,
    Protocol,
    CleanupIncomplete,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum TrackingState {
    Opening,
    Recording(Option<FrameProgress>),
    Finishing(Option<FrameProgress>),
    Complete(Option<FrameProgress>),
}

/// Owns the fresh output handle and its single durable history writer.
/// The host allocates never-reused account/session IDs and owner identities.
pub struct TrackedOutput {
    output: OutputWorker,
    path: Option<PathBuf>,
    session: Option<HistorySession>,
    load: Ticket,
    writer: Option<FrameWriter>,
    last: Option<FrameReceipt>,
    finalizing: Option<(FrameReceipt, StoredOutcome)>,
    admitted: bool,
    completed: Option<Option<FrameProgress>>,
    failure: Option<TrackingError>,
}

impl TrackedOutput {
    /// Bind before any playback command. Do not retain a raw output handle.
    /// No DB work on the caller; first valid format creates the writer.
    pub fn bind(output: OutputWorker, path: PathBuf, session: HistorySession) -> Result<Self,TrackingError> {
        Self::validate(&session)?;
        if output.load_ticket()!=session.load { return Err(TrackingError::InvalidSession); }
        let load=session.load;
        Ok(Self { output, path:Some(path), session:Some(session), load, writer:None,
            last:None,finalizing:None,admitted:false,completed:None,failure:None })
    }

    fn validate(s:&HistorySession) -> Result<(),TrackingError> {
        valid_text(&s.account,128).map_err(|_|TrackingError::InvalidSession)?;
        valid_text(&s.id,128).map_err(|_|TrackingError::InvalidSession)?;
        valid_text(s.track.key().provider(),64).map_err(|_|TrackingError::InvalidSession)?;
        valid_text(s.track.key().id(),512).map_err(|_|TrackingError::InvalidSession)?;
        if s.load.session()==0 || s.load.session()!=s.load.revision()
            || s.load.owner().get()>i64::MAX as u64 || s.load.session()>i64::MAX as u64
            || s.track.duration_ms()>i64::MAX as u64
        { return Err(TrackingError::InvalidSession); }
        Ok(())
    }

    pub fn snapshot(&self) -> Option<Snapshot> { self.output.snapshot() }
    pub fn stop(&self) { self.output.stop(); }

    /// Do not start/resume before durable session creation is acknowledged.
    pub fn set_paused(&self,ticket:Ticket,paused:bool)->Result<(),TrackingError> {
        self.commands_allowed()?;
        if !paused && !self.admitted { return Err(TrackingError::NotReady); }
        self.output.set_paused(ticket,paused).map_err(TrackingError::Output)
    }

    pub fn seek(&self,ticket:Ticket,position_ms:u64)->Result<(),TrackingError> {
        self.commands_allowed()?;
        if !self.admitted { return Err(TrackingError::NotReady); }
        self.output.seek(ticket,position_ms).map_err(TrackingError::Output)
    }

    fn commands_allowed(&self)->Result<(),TrackingError> {
        if let Some(e)=self.failure { return Err(e); }
        if self.completed.is_some() || self.finalizing.is_some() {
            return Err(TrackingError::Output(PlaybackError::Stopped));
        }
        Ok(())
    }

    /// A failed tick is sticky and requests stop, never silently plays
    /// without durable history. Keep the handle for explicit recovery.
    pub fn tick(&mut self)->Result<TrackingState,TrackingError> {
        if let Some(e)=self.failure { return Err(e); }
        if let Some(p)=self.completed { return Ok(TrackingState::Complete(p)); }
        let result=self.poll();
        if let Err(e)=result { self.failure=Some(e); self.output.stop(); }
        result
    }
}

fn terminal(phase:OutputPhase)->Option<StoredOutcome> {
    match phase {
        OutputPhase::Ended=>Some(StoredOutcome::NaturalEnd),
        OutputPhase::Stopped=>Some(StoredOutcome::Stopped),
        OutputPhase::Failed(_)=>Some(StoredOutcome::Failed),
        _=>None,
    }
}
