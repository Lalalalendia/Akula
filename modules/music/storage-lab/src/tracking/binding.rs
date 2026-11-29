use super::{HistorySession, TrackedOutput, TrackingError};
use crate::{managed::HistoryLease, valid_text};
use akula_music_wasapi_lab::output_worker::OutputWorker;
use std::{path::PathBuf, sync::Arc};

impl TrackedOutput {
    pub fn bind(output: OutputWorker, path: PathBuf, session: HistorySession) -> Result<Self,TrackingError> {
        Self::bind_inner(output,path,session,None)
    }

    pub(crate) fn bind_managed(output: OutputWorker, lease: Arc<HistoryLease>, session: HistorySession) -> Result<Self,TrackingError> {
        if lease.owner != session.load.owner() || lease.session_id()!=session.id {
            return Err(TrackingError::InvalidSession);
        }
        Self::bind_inner(output,lease.database.clone(),session,Some(lease))
    }

    /// Bind before any playback command. Do not retain a raw output handle.
    /// No DB work on the caller; first valid format creates the writer.
    fn bind_inner(output: OutputWorker, path: PathBuf, session: HistorySession, lease: Option<Arc<HistoryLease>>) -> Result<Self,TrackingError> {
        Self::validate(&session)?;
        if output.load_ticket()!=session.load { return Err(TrackingError::InvalidSession); }
        let load=session.load;
        Ok(Self { output, path:Some(path), session:Some(session), load, writer:None,
            last:None,finalizing:None,admitted:false,completed:None,failure:None,lease })
    }

    pub(super) fn validate(s:&HistorySession) -> Result<(),TrackingError> {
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
}
