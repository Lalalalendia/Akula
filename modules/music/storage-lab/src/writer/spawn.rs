use super::{FrameSession, FrameWriter, WriterError, WriterState, WRITER_SLOTS, run};
use crate::managed::HistoryLease;
use std::{path::PathBuf, sync::{Arc, Mutex, mpsc}, thread};

impl FrameWriter {
    pub fn spawn(path: PathBuf, session: FrameSession) -> Result<Self, WriterError> {
        Self::spawn_inner(path,session,None)
    }

    #[cfg(any(test, feature = "playback-adapter"))]
    pub(crate) fn spawn_managed(lease: Arc<HistoryLease>, session: FrameSession) -> Result<Self, WriterError> {
        Self::spawn_inner(lease.database.clone(),session,Some(lease))
    }

    /// Only fresh persistent IDs are admitted. Reopening an old session
    /// requires explicit host recovery, never automatic playback adoption.
    fn spawn_inner(path: PathBuf, session: FrameSession, lease: Option<Arc<HistoryLease>>) -> Result<Self, WriterError> {
        let (send, receive)=mpsc::sync_channel(WRITER_SLOTS);
        let state=Arc::new(Mutex::new(WriterState::Opening));
        let published=state.clone();
        let handle=thread::Builder::new().name("akula-music-storage".into())
            .spawn(move || {
                let result=run::write(path,session,receive,&published,lease.as_deref());
                if result.is_err() { run::publish(&published,WriterState::Failed); }
                result
            }).map_err(|_| WriterError::Spawn)?;
        Ok(Self {send,state,handle:Some(handle),finishing:false})
    }
}
