//! Exclusive owner of a dedicated local history directory.
//! Only cooperating managed entrypoints participate in this protocol.
mod allocate; #[cfg(test)] mod writer_lease;
#[cfg(feature = "playback-adapter")] mod playback;
#[cfg(all(windows, feature = "playback-adapter"))] mod local;

use crate::{Store, StoreError};
#[cfg(feature = "playback-adapter")]
use crate::tracking::TrackingError;
#[cfg(feature = "playback-adapter")]
use akula_music_wasapi_lab::output_worker::PlaybackError;
use std::{fs::{self, File, OpenOptions, TryLockError}, io, num::NonZeroU64, path::{Path, PathBuf}, sync::Arc};

const DB_NAME: &str = "history.sqlite3";
const LOCK_NAME: &str = "history.owner.lock";

#[derive(Debug)]
pub enum HistoryError {
    Busy,
    Io(io::Error),
    Store(StoreError),
    Invalid,
    #[cfg(feature = "playback-adapter")]
    Output(PlaybackError),
    #[cfg(feature = "playback-adapter")]
    Tracking(TrackingError),
}
impl From<io::Error> for HistoryError {
    fn from(e:io::Error)->Self {Self::Io(e)}
}
impl From<StoreError> for HistoryError {
    fn from(e:StoreError)->Self {Self::Store(e)}
}

pub(crate) struct HistoryLease {
    pub(crate) database: PathBuf,
    pub(crate) owner: NonZeroU64,
    _lock: File,
}
impl HistoryLease {
    pub(crate) fn session_id(&self)->String {
        format!("managed:{}",self.owner.get())
    }
}

/// One fresh controller and one managed playback per acquisition. No Clone.
/// Acquire and start on a host/background owner, not the audio or UI thread.
pub struct HistoryOwner {
    lease: Arc<HistoryLease>,
    recovered: usize,
}

impl HistoryOwner {
    /// Existing, private, stable local directory. Do not remove/replace the
    /// lock file, rename the directory or alias/copy the DB while it is live.
    /// No PID/timeout/heartbeat heuristic can authorize recovery.
    pub fn acquire(directory:&Path)->Result<Self,HistoryError> {
        let dir=fs::canonicalize(directory)?;
        if !dir.is_dir() {return Err(HistoryError::Invalid)}
        let database=dir.join(DB_NAME);
        let lock_path=dir.join(LOCK_NAME);
        regular_or_missing(&database)?;
        regular_or_missing(&lock_path)?;
        let lock=OpenOptions::new().read(true).write(true).create(true).truncate(false).open(lock_path)?;
        match lock.try_lock() {
            Ok(())=>{},
            Err(TryLockError::WouldBlock)=>return Err(HistoryError::Busy),
            Err(TryLockError::Error(e))=>return Err(e.into()),
        }
        let (owner,recovered)=allocate::claim(&mut Store::open(&database)?)?;
        Ok(Self{lease:Arc::new(HistoryLease{database,owner,_lock:lock}),recovered})
    }

    pub fn owner(&self)->NonZeroU64 {self.lease.owner}
    pub fn recovered(&self)->usize {self.recovered}
    pub fn database_path(&self)->&Path {&self.lease.database}
}

fn regular_or_missing(path:&Path)->Result<(),HistoryError> {
    match fs::symlink_metadata(path) {
        Ok(m) if m.is_file()=>Ok(()),
        Ok(_)=>Err(HistoryError::Invalid),
        Err(e) if e.kind()==io::ErrorKind::NotFound=>Ok(()),
        Err(e)=>Err(e.into()),
    }
}
