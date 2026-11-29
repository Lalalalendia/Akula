//! A bounded asynchronous owner of estimated history, never an audio/UI thread.
mod owner;
mod run; pub mod maintenance;

use super::Observation;
use crate::{StoreError,valid_text};
use std::{path::PathBuf,sync::{Arc,Mutex,mpsc::{self,SyncSender,TrySendError}},thread::{self,JoinHandle}};

pub const WRITER_SLOTS:usize=8;

/// A validated bounded receipt, owned by the sender until queue admission.
/// Construct only from an explicitly credited external observation.
#[derive(Clone,Debug,Eq,PartialEq)]
pub struct OwnedObservation {
    seq:i64,observed_at_ms:i64,estimated_ms:i64,
    source:String,title:String,artist:String,album:String,
}
impl OwnedObservation {
    pub fn new(r:Observation<'_>)->Result<Self,StoreError> {
        r.validate()?;
        Ok(Self{seq:r.seq,observed_at_ms:r.observed_at_ms,estimated_ms:r.estimated_ms,
            source:r.source.into(),title:r.title.into(),artist:r.artist.into(),album:r.album.into()})
    }
    fn borrowed(&self)->Observation<'_> {
        Observation{seq:self.seq,observed_at_ms:self.observed_at_ms,estimated_ms:self.estimated_ms,
            source:&self.source,title:&self.title,artist:&self.artist,album:&self.album}
    }
}

/// Acknowledges durable receipts only; zero means no receipt committed.
#[derive(Clone,Copy,Debug,Default,Eq,PartialEq)]
pub struct CommitPrefix {
    pub session:Option<i64>,
    pub seq:i64,
}

#[derive(Clone,Copy,Debug,Eq,PartialEq)]
pub enum Failure { Busy, InvalidDirectory, Io, Database }

#[derive(Clone,Copy,Debug,Eq,PartialEq)]
pub enum State {
    Opening,
    Ready(CommitPrefix),
    Closed(CommitPrefix),
    Failed(CommitPrefix,Failure),
}

#[derive(Clone,Copy,Debug,Eq,PartialEq)]
pub enum WriterError { InvalidScope, Spawn, NotReady, Busy, Full, Closed, Panicked }

pub struct ExternalWriter {
    send:Option<SyncSender<OwnedObservation>>,
    state:Arc<Mutex<State>>,
    handle:Option<JoinHandle<()>>,
}
impl ExternalWriter {
    /// Explicit local consent is the host's responsibility. The existing
    /// directory must be private, stable and reserved for external history.
    /// All file locks, database opening and writes occur on the worker.
    pub fn spawn(directory:PathBuf,scope:String)->Result<Self,WriterError> {
        valid_text(&scope,128).map_err(|_|WriterError::InvalidScope)?;
        let (send,receive)=mpsc::sync_channel(WRITER_SLOTS);
        let state=Arc::new(Mutex::new(State::Opening));
        let published=state.clone();
        let handle=thread::Builder::new().name("akula-external-history".into())
            .spawn(move||run::run(&directory,&scope,receive,&published))
            .map_err(|_|WriterError::Spawn)?;
        Ok(Self{send:Some(send),state,handle:Some(handle)})
    }

    /// Enqueue one bounded receipt, not a commit acknowledgment. On Full
    /// or Busy keep the identical receipt and retry from the host, never
    /// skip its sequence. No automatic retries or blocking sends.
    pub fn try_append(&self,receipt:&OwnedObservation)->Result<(),WriterError> {
        let send=self.send.as_ref().ok_or(WriterError::Closed)?;
        match self.state() {
            Some(State::Ready(_))=>{},
            Some(State::Opening)=>return Err(WriterError::NotReady),
            None=>return Err(WriterError::Busy),
            _=>return Err(WriterError::Closed),
        }
        send.try_send(receipt.clone()).map_err(|e|match e {
            TrySendError::Full(_)=>WriterError::Full,
            TrySendError::Disconnected(_)=>WriterError::Closed,
        })
    }

    /// No waiting for SQLite or the state mutex on the caller.
    pub fn state(&self)->Option<State> {
        self.state.try_lock().ok().map(|s|*s)
    }

    /// Stop admission and drain the bounded accepted queue. If a database
    /// error occurs, stop at the confirmed prefix instead of skipping a row.
    pub fn close(&mut self) {self.send.take();}

    /// Never join a running worker. Read terminal state after completion
    /// to distinguish a drained queue from a failed committed prefix.
    pub fn join_finished(&mut self)->Result<bool,WriterError> {
        if self.handle.as_ref().is_some_and(|h|!h.is_finished()) {return Ok(false);}
        if let Some(h)=self.handle.take() {h.join().map_err(|_|WriterError::Panicked)?;}
        Ok(true)
    }
}
impl Drop for ExternalWriter {
    fn drop(&mut self){self.close();}
}
