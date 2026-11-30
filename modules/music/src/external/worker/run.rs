use super::{Backend,Fault,Operation,Reply,Token,actor::Actor};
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
        Ok(backend)=>Actor::new(backend),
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
