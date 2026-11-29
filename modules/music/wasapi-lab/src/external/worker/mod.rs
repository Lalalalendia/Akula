//! Bounded host control for an external player. No network or PCM credit.
mod protocol;
mod run; mod actor; pub mod service;
#[cfg(windows)] mod native;
pub use protocol::{Backend,Fault,Operation,Reply,Response,Token};

use std::{sync::{Arc,atomic::{AtomicBool,AtomicU64,AtomicU8,Ordering},mpsc::{self,Receiver,SyncSender,TryRecvError,TrySendError}},thread::{self,JoinHandle}};

static NEXT_OWNER:AtomicU64=AtomicU64::new(1);

#[derive(Clone,Copy,Debug,Eq,PartialEq)]
pub enum Phase {Opening,Ready,Failed,Closed}

#[derive(Clone,Copy,Debug,Eq,PartialEq)]
pub enum WorkerError {Busy,NotReady,Closed,Exhausted,Spawn,Panicked,Protocol}

pub struct ExternalWorker {
    owner:u64,
    next:u64,
    pending:Option<Token>,
    send:SyncSender<(Token,Operation)>,
    receive:Receiver<Reply>,
    phase:Arc<AtomicU8>,
    stopped:Arc<AtomicBool>,
    handle:Option<JoinHandle<()>>,
}

impl ExternalWorker {
    pub fn spawn<B:Backend+'static>(factory:impl FnOnce()->Result<B,Fault>+Send+'static)
        ->Result<Self,WorkerError>
    {
        let owner=loop {
            let current=NEXT_OWNER.load(Ordering::Acquire);
            let next=current.checked_add(1).ok_or(WorkerError::Exhausted)?;
            if NEXT_OWNER.compare_exchange_weak(current,next,Ordering::AcqRel,Ordering::Acquire).is_ok(){break current}
        };
        let (send,commands)=mpsc::sync_channel(1);
        let (replies,receive)=mpsc::sync_channel(1);
        let phase=Arc::new(AtomicU8::new(0));
        let stopped=Arc::new(AtomicBool::new(false));
        let (p,s)=(phase.clone(),stopped.clone());
        let handle=thread::Builder::new().name("akula-external-music".into())
            .spawn(move||run::run(factory,commands,replies,p,s)).map_err(|_|WorkerError::Spawn)?;
        Ok(Self{owner,next:1,pending:None,send,receive,phase,stopped,handle:Some(handle)})
    }
    pub fn phase(&self)->Phase {
        match self.phase.load(Ordering::Acquire) {0=>Phase::Opening,1=>Phase::Ready,2=>Phase::Failed,_=>Phase::Closed}
    }
    /// One outstanding operation (including unread response). Never queues
    /// a sequence of potentially stale external commands behind native I/O.
    pub fn submit(&mut self,op:Operation)->Result<Token,WorkerError> {
        if self.stopped.load(Ordering::Acquire) {return Err(WorkerError::Closed);}
        match self.phase() {Phase::Ready=>{},Phase::Opening=>return Err(WorkerError::NotReady),_=>return Err(WorkerError::Closed)}
        if self.pending.is_some() {return Err(WorkerError::Busy);}
        let request=Token{owner:self.owner,request:self.next};
        let next=self.next.checked_add(1).ok_or(WorkerError::Exhausted)?;
        self.send.try_send((request,op)).map_err(|e|match e{
            TrySendError::Full(_)=>WorkerError::Busy,TrySendError::Disconnected(_)=>WorkerError::Closed,
        })?;
        self.next=next;
        self.pending=Some(request);
        Ok(request)
    }
    pub fn poll(&mut self)->Result<Option<Reply>,WorkerError> {
        if self.stopped.load(Ordering::Acquire) {return Err(WorkerError::Closed);}
        let Some(expected)=self.pending else{return Ok(None)};
        match self.receive.try_recv() {
            Ok(reply)=>{self.pending=None;if reply.request!=expected{return Err(WorkerError::Protocol)}Ok(Some(reply))}
            Err(TryRecvError::Empty)=>Ok(None),
            Err(TryRecvError::Disconnected)=>{self.pending=None;Err(WorkerError::Closed)}
        }
    }
    /// In-flight native I/O cannot be forcibly interrupted. Stop fences
    /// subsequent operations and never waits on the calling thread.
    pub fn stop(&self){self.stopped.store(true,Ordering::Release);}
    pub fn join_finished(&mut self)->Result<bool,WorkerError> {
        if self.handle.as_ref().is_some_and(|h|!h.is_finished()){return Ok(false);}
        if let Some(h)=self.handle.take(){h.join().map_err(|_|WorkerError::Panicked)?;}
        Ok(true)
    }
}
impl Drop for ExternalWorker {fn drop(&mut self){self.stop();}}
