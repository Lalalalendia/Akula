use super::{Backend,Fault,Operation,Reply,Response,Token};
use crate::external::{MAX_SESSIONS,ProbeError};
use std::{sync::{Arc,atomic::{AtomicBool,AtomicU8,Ordering},mpsc::{Receiver,SyncSender,RecvTimeoutError}},time::Duration};

struct Lifecycle(Arc<AtomicU8>);
impl Drop for Lifecycle {
    fn drop(&mut self) {
        if self.0.load(Ordering::Acquire)!=2 {self.0.store(3,Ordering::Release);}
    }
}

pub(super) fn run<B:Backend>(factory:impl FnOnce()->Result<B,Fault>,
    receive:Receiver<(Token,Operation)>,send:SyncSender<Reply>,
    phase:Arc<AtomicU8>,stop:Arc<AtomicBool>)
{
    let _lifecycle=Lifecycle(phase.clone());
    if stop.load(Ordering::Acquire){return}
    let mut actor=match factory(){
        Ok(backend)=>Actor{backend,listing:None,selection:None},
        Err(_)=>{phase.store(2,Ordering::Release);return}
    };
    if stop.load(Ordering::Acquire){return}
    phase.store(1,Ordering::Release);
    loop {
        if stop.load(Ordering::Acquire){break}
        let (request,op)=match receive.recv_timeout(Duration::from_millis(25)){
            Ok(c)=>c,Err(RecvTimeoutError::Timeout)=>continue,Err(RecvTimeoutError::Disconnected)=>break,
        };
        if stop.load(Ordering::Acquire){break}
        let result=actor.execute(request,op);
        if stop.load(Ordering::Acquire){break}
        if send.try_send(Reply{request,result}).is_err(){break}
    }
}

struct Actor<B> {
    backend:B,
    listing:Option<(Token,usize)>,
    selection:Option<Token>,
}
impl<B:Backend> Actor<B> {
    fn clear(&mut self){self.selection=None;self.backend.clear();}
    fn require(&self,token:Token)->Result<(),Fault>{
        if self.selection!=Some(token){return Err(Fault::Stale)}
        Ok(())
    }
    fn execute(&mut self,request:Token,op:Operation)->Result<Response,Fault>{
        match op {
            Operation::List=>{
                self.clear();self.listing=None;
                let names=self.backend.list()?;
                if names.len()>MAX_SESSIONS{return Err(ProbeError::TooManySessions.into())}
                self.listing=Some((request,names.len()));
                Ok(Response::Listed{listing:request,names})
            }
            Operation::Select{listing,index}=>{
                let Some((token,len))=self.listing else{return Err(Fault::Stale)};
                if token!=listing{return Err(Fault::Stale)}
                self.clear();
                if index>=len{return Err(ProbeError::InvalidSelection.into())}
                match self.backend.select(index){
                    Ok(status)=>{self.selection=Some(request);Ok(Response::Selected{selection:request,status})}
                    Err(e)=>{self.clear();Err(e)}
                }
            }
            Operation::Status{selection}=>{
                self.require(selection)?;
                let result=self.backend.status().map(Response::Status);
                if result.is_err(){self.clear();}
                result
            }
            Operation::Control{selection,command}=>{
                self.require(selection)?;
                let result=self.backend.control(command).map(Response::Accepted);
                if result.is_err(){self.clear();}
                result
            }
            Operation::Clear{selection}=>{
                self.require(selection)?;self.clear();Ok(Response::Cleared)
            }
        }
    }
}
