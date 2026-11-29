use super::publish;
use crate::writer::{Command, FrameSession, WriterState};
use crate::{Store, StoreError, managed::HistoryLease};
use std::{path::PathBuf,sync::{Mutex,mpsc::Receiver}};

pub(in crate::writer) fn write(path: PathBuf, s: FrameSession, receive: Receiver<Command>,
    state: &Mutex<WriterState>, lease: Option<&HistoryLease>) -> Result<(),StoreError>
{
    let mut store=Store::open(&path)?;
    let created=match lease {
        Some(l) if l.owner==s.load.owner() && l.session_id()==s.id =>
            store.begin_managed_frames(&s.account,&s.id,&s.track,s.duration_ms,s.load,s.sample_rate)?,
        Some(_) => return Err(StoreError::Conflict),
        None => store.begin_frames(&s.account,&s.id,&s.track,s.duration_ms,s.load,s.sample_rate)?,
    };
    if !created {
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
