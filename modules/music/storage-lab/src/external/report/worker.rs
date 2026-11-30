//! Bounded report reader; one outstanding request including unread reply.
use super::{Bounds,Report,ReportError};
mod spawn; pub use spawn::{HistoryReply,HistoryTask};
use std::{sync::mpsc::{Receiver,SyncSender,TryRecvError,TrySendError},thread::JoinHandle};

#[derive(Clone,Copy,Debug,Eq,PartialEq)]
pub enum ReaderError { InvalidScope,Spawn,Busy,Closed,Panicked }

pub struct ReportReader<T=Report,Q=Bounds> {
    send:Option<SyncSender<Q>>,
    receive:Receiver<Result<T,ReportError>>,
    pending:bool,
    handle:Option<JoinHandle<()>>,
}
impl<T,Q> ReportReader<T,Q> {
    pub fn request(&mut self,query:Q)->Result<(),ReaderError> {
        let send=self.send.as_ref().ok_or(ReaderError::Closed)?;
        if self.pending{return Err(ReaderError::Busy);}
        send.try_send(query).map_err(|e|match e{
            TrySendError::Full(_)=>ReaderError::Busy,TrySendError::Disconnected(_)=>ReaderError::Closed,
        })?;
        self.pending=true;
        Ok(())
    }
    pub fn pending(&self)->bool {self.pending}
    /// None is not an empty history: it means no completed response yet.
    pub fn poll(&mut self)->Result<Option<Result<T,ReportError>>,ReaderError> {
        if !self.pending{return Ok(None);}
        match self.receive.try_recv() {
            Ok(r)=>{self.pending=false;Ok(Some(r))}
            Err(TryRecvError::Empty)=>Ok(None),
            Err(TryRecvError::Disconnected)=>{self.pending=false;Err(ReaderError::Closed)}
        }
    }
    pub fn close(&mut self){self.send.take();}
    pub fn join_finished(&mut self)->Result<bool,ReaderError> {
        if self.handle.as_ref().is_some_and(|h|!h.is_finished()){return Ok(false);}
        if let Some(h)=self.handle.take(){h.join().map_err(|_|ReaderError::Panicked)?;}
        Ok(true)
    }
}
impl<T,Q> Drop for ReportReader<T,Q> {
    fn drop(&mut self){self.close();}
}
