use super::{ClearError,ClearReceipt,clear_history};
use crate::valid_text;
use std::{path::PathBuf,sync::{atomic::{AtomicBool,Ordering},mpsc::{self,Receiver,TryRecvError}},thread::{self,JoinHandle}};

static EXCLUSIVE:AtomicBool=AtomicBool::new(false);
struct Lease;
impl Lease {
    fn acquire()->Result<Self,TaskError> {
        EXCLUSIVE.compare_exchange(false,true,Ordering::AcqRel,Ordering::Acquire)
            .map(|_|Self).map_err(|_|TaskError::Busy)
    }
}
impl Drop for Lease {
    fn drop(&mut self){EXCLUSIVE.store(false,Ordering::Release);}
}

#[derive(Clone,Copy,Debug,Eq,PartialEq)]
pub enum TaskError {InvalidScope,Busy,Spawn,Disconnected,Panicked}

/// One explicitly requested deletion. Dropping the handle does NOT cancel
/// an accepted operation. A result is delivered exactly once, only after
/// the transaction returns and the connection/owner lock are released.
pub struct ClearTask {
    receive:Receiver<Result<ClearReceipt,ClearError>>,
    handle:Option<JoinHandle<()>>,
    pending:bool,
}
impl ClearTask {
    pub fn spawn(directory:PathBuf,scope:String)->Result<Self,TaskError> {
        valid_text(&scope,128).map_err(|_|TaskError::InvalidScope)?;
        let lease=Lease::acquire()?;
        let (send,receive)=mpsc::sync_channel(1);
        let handle=thread::Builder::new().name("akula-external-clear".into()).spawn(move|| {
            let _lease=lease;
            let result=clear_history(&directory,&scope);
            let _=send.send(result);
        }).map_err(|_|TaskError::Spawn)?;
        Ok(Self{receive,handle:Some(handle),pending:true})
    }
    pub fn pending(&self)->bool {self.pending}
    pub fn poll(&mut self)->Result<Option<Result<ClearReceipt,ClearError>>,TaskError> {
        if !self.pending{return Ok(None);}
        match self.receive.try_recv() {
            Ok(result)=>{self.pending=false;Ok(Some(result))}
            Err(TryRecvError::Empty)=>Ok(None),
            Err(TryRecvError::Disconnected)=>{self.pending=false;Err(TaskError::Disconnected)}
        }
    }
    pub fn join_finished(&mut self)->Result<bool,TaskError> {
        if self.handle.as_ref().is_some_and(|h|!h.is_finished()){return Ok(false);}
        if let Some(h)=self.handle.take(){h.join().map_err(|_|TaskError::Panicked)?;}
        Ok(true)
    }
}
