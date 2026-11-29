use super::{CommitPrefix,Failure,OwnedObservation,State,owner::Owner};
use super::super::ExternalHistory;
use std::{path::Path,sync::{Mutex,mpsc::Receiver}};

fn publish(state:&Mutex<State>,value:State) {
    // The host never holds this lock across I/O and only uses try_lock.
    *state.lock().unwrap_or_else(|e|e.into_inner())=value;
}

pub(super) fn run(directory:&Path,scope:&str,receive:Receiver<OwnedObservation>,state:&Mutex<State>) {
    let mut prefix=CommitPrefix::default();
    let result=write(directory,scope,receive,state,&mut prefix);
    publish(state,match result {
        Ok(())=>State::Closed(prefix),
        Err(e)=>State::Failed(prefix,e),
    });
}

fn write(directory:&Path,scope:&str,receive:Receiver<OwnedObservation>,state:&Mutex<State>,
    prefix:&mut CommitPrefix)->Result<(),Failure>
{
    let owner=Owner::acquire(directory)?;
    let mut db=ExternalHistory::open(&owner.database).map_err(|_|Failure::Database)?;
    let session=db.begin(scope).map_err(|_|Failure::Database)?;
    prefix.session=Some(session);
    publish(state,State::Ready(*prefix));
    for receipt in receive {
        db.append(scope,session,receipt.borrowed()).map_err(|_|Failure::Database)?;
        prefix.seq=prefix.seq.max(receipt.seq);
        publish(state,State::Ready(*prefix));
    }
    // Reverse declaration order closes SQLite before releasing the lock.
    Ok(())
}
