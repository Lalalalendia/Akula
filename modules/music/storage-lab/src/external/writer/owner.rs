use super::Failure;
use std::{fs::{self,File,OpenOptions,TryLockError},io,path::{Path,PathBuf}};

const DATABASE:&str="external-history.sqlite3";
const LOCK:&str="external-history.owner.lock";

/// The lock is held through actual SQLite connection teardown, including
/// a detached worker draining after UI close. Cooperative local protocol.
pub(super) struct Owner {
    pub(super) database:PathBuf,
    _lock:File,
}
impl Owner {
    pub(super) fn acquire(directory:&Path)->Result<Self,Failure> {
        let dir=fs::canonicalize(directory).map_err(|_|Failure::Io)?;
        if !dir.is_dir(){return Err(Failure::InvalidDirectory);}
        let database=dir.join(DATABASE);
        let lock_path=dir.join(LOCK);
        regular_or_missing(&database)?;
        regular_or_missing(&lock_path)?;
        let lock=OpenOptions::new().read(true).write(true).create(true).truncate(false)
            .open(lock_path).map_err(|_|Failure::Io)?;
        match lock.try_lock() {
            Ok(())=>{},
            Err(TryLockError::WouldBlock)=>return Err(Failure::Busy),
            Err(TryLockError::Error(_))=>return Err(Failure::Io),
        }
        Ok(Self{database,_lock:lock})
    }
}
fn regular_or_missing(path:&Path)->Result<(),Failure> {
    match fs::symlink_metadata(path) {
        Ok(m) if m.is_file()=>Ok(()),
        Ok(_)=>Err(Failure::InvalidDirectory),
        Err(e) if e.kind()==io::ErrorKind::NotFound=>Ok(()),
        Err(_)=>Err(Failure::Io),
    }
}
