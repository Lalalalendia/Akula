//! One speculative cache per currently playing track. The network task shares
//! the session only for its lifetime; no new token copies or audio owners.
use super::playback::Prepared;
use akula_music::direct_ipc::{Phase,Status};
use aquilum_core::music_catalog::yandex::{Client,Session,Error};
use std::{sync::{Arc,atomic::{AtomicBool,Ordering}},thread::{self,JoinHandle},time::Duration};

const LEAD_MS:u64=45_000;
pub(super) fn eligible(status:Status,duration_ms:u64)->bool{
    status.phase==Phase::Playing&&status.accepted&&!status.pending&&!status.joined
        && duration_ms>0&&status.position_ms<=duration_ms
        && duration_ms-status.position_ms<=LEAD_MS
}

/// The attempted key stays recorded even when the thread fails to spawn,
/// so repeated status polls cannot cause an unbounded retry loop.
pub(super) struct Flight<T>{
    track:String,cancel:Arc<AtomicBool>,task:Option<JoinHandle<Result<T,Error>>>,
}
pub(super) type Prefetch=Flight<Prepared>;
impl<T:Send+'static> Flight<T>{
    fn spawn(track:String,load:impl FnOnce(&AtomicBool)->Result<T,Error>+Send+'static)->Self{
        let cancel=Arc::new(AtomicBool::new(false));let flag=cancel.clone();
        let task=thread::Builder::new().name("akula-music-prefetch".into())
            .spawn(move||load(&flag)).ok();
        Self{track,cancel,task}
    }
    pub(super) fn cancel(&self){self.cancel.store(true,Ordering::Release);}
    pub(super) fn obsolete(&self,next:Option<&str>)->bool{next!=Some(self.track.as_str())||self.cancel.load(Ordering::Acquire)}
    pub(super) fn finished(&self)->bool{self.task.as_ref().is_none_or(|task|task.is_finished())}
    /// Take only the intended result. A different track drops/cancels this
    /// flight; a failed matching transfer is reported, not silently retried.
    pub(super) fn take(mut self,track:&str,parent:&AtomicBool)->Option<Result<T,Error>>{
        if self.track!=track||self.cancel.load(Ordering::Acquire){return None;}
        let task=self.task.take()?;
        while !task.is_finished(){
            if parent.load(Ordering::Acquire){self.cancel();}
            thread::sleep(Duration::from_millis(10));
        }
        let result=task.join().unwrap_or(Err(Error::Io));
        Some(if parent.load(Ordering::Acquire){Err(Error::Cancelled)}else{result})
    }
}
impl Prefetch{
    pub(super) fn start(client:Arc<Client>,session:Arc<Session>,track:String)->Self{
        let id=track.clone();
        Self::spawn(track,move|cancel|Prepared::load(&client,&session,&id,cancel))
    }
}
impl<T> Drop for Flight<T>{
    fn drop(&mut self){
        self.cancel.store(true,Ordering::Release);
        // Keep the worker admission lease until the transfer has exited.
        if let Some(task)=self.task.take(){let _=task.join();}
    }
}

#[cfg(test)] mod tests;
