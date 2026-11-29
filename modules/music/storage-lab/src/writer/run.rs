use super::{Command, FrameSession, WriterState};
use crate::{Store, StoreError};
use std::{path::PathBuf, sync::{Mutex, mpsc::Receiver}};

pub(super) fn publish(state: &Mutex<WriterState>, value: WriterState) {
    *state.lock().unwrap_or_else(|e| e.into_inner())=value;
}

pub(super) fn write(path: PathBuf, s: FrameSession, receive: Receiver<Command>,
    state: &Mutex<WriterState>) -> Result<(),StoreError>
{
    let mut store=Store::open(&path)?;
    if !store.begin_frames(&s.account,&s.id,&s.track,s.duration_ms,s.load,s.sample_rate)? {
        return Err(StoreError::Conflict);
    }
    publish(state,WriterState::Committed(store.frame_progress(&s.account,&s.id)?));
    while let Ok(command)=receive.recv() {
        let (progress,done)=match command {
            Command::Checkpoint(r) => (store.checkpoint_frames(&s.account,&s.id,r)?,false),
            Command::Finish(r,o) => (store.finish_frames(&s.account,&s.id,r,o)?,true),
        };
        publish(state,WriterState::Committed(progress));
        if done { break; }
    }
    Ok(())
}
