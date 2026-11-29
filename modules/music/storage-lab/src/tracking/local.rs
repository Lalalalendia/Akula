use super::{HistorySession, TrackedOutput, TrackingError};
use akula_music_wasapi_lab::output_worker::OutputWorker;
use std::path::PathBuf;

impl TrackedOutput {
    /// Opt-in laboratory entrypoint. Uses the existing process-wide audio
    /// admission; caller retains this wrapper until Complete or recovery.
    pub fn open_local(audio:PathBuf,database:PathBuf,session:HistorySession)->Result<Self,TrackingError> {
        Self::validate(&session)?;
        let output=OutputWorker::spawn_local(audio,session.load).map_err(TrackingError::Output)?;
        Self::bind(output,database,session)
    }
}
