//! Bounded report reader; one outstanding request including unread reply.
use super::{Bounds,Report,ReportError,read_report};
use crate::valid_text;
use std::{path::PathBuf,sync::mpsc::{self,Receiver,SyncSender,TryRecvError,TrySendError},thread::{self,JoinHandle}};

#[derive(Clone,Copy,Debug,Eq,PartialEq)]
pub enum ReaderError { InvalidScope,Spawn,Busy,Closed,Panicked }

pub struct ReportReader {
    send:Option<SyncSender<Bounds>>,
    receive:Receiver<Result<Report,ReportError>>,
    pending:bool,
    handle:Option<JoinHandle<()>>,
}
impl ReportReader {
    /// Opening a reader does not access the filesystem or create a history.
    /// The fixed scope cannot change during the worker's lifetime.
    pub fn spawn(directory:PathBuf,scope:String)->Result<Self,ReaderError> {
        valid_text(&scope,128).map_err(|_|ReaderError::InvalidScope)?;
        let (send,requests)=mpsc::sync_channel(1);
        let (reply,receive)=mpsc::sync_channel(1);
        let handle=thread::Builder::new().name("akula-external-report".into())
            .spawn(move|| {
                for bounds in requests {
                    if reply.send(read_report(&directory,&scope,bounds)).is_err(){break;}
                }
            }).map_err(|_|ReaderError::Spawn)?;
        Ok(Self{send:Some(send),receive,pending:false,handle:Some(handle)})
    }
    pub fn request(&mut self,bounds:Bounds)->Result<(),ReaderError> {
        let send=self.send.as_ref().ok_or(ReaderError::Closed)?;
        if self.pending{return Err(ReaderError::Busy);}
        send.try_send(bounds).map_err(|e|match e{
            TrySendError::Full(_)=>ReaderError::Busy,TrySendError::Disconnected(_)=>ReaderError::Closed,
        })?;
        self.pending=true;
        Ok(())
    }
    pub fn pending(&self)->bool {self.pending}
    /// None is not an empty history: it means no completed response yet.
    pub fn poll(&mut self)->Result<Option<Result<Report,ReportError>>,ReaderError> {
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
impl Drop for ReportReader {
    fn drop(&mut self){self.close();}
}
