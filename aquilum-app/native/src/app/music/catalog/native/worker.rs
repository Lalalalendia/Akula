//! Single background owner: no credential material or network I/O in widgets.
use aquilum_core::music_catalog::{SearchResults,yandex::{Account,Error}};
use std::{sync::{Arc,atomic::{AtomicBool,Ordering},mpsc::{self,Receiver,SyncSender,TryRecvError}},thread};

static ACTIVE:AtomicBool=AtomicBool::new(false);
struct Lease;
impl Lease{
    fn acquire()->Result<Self,()>{
        ACTIVE.compare_exchange(false,true,Ordering::AcqRel,Ordering::Acquire).map(|_|Self).map_err(|_|())
    }
}
impl Drop for Lease{fn drop(&mut self){ACTIVE.store(false,Ordering::Release);}}
mod playback; mod login; mod session; mod requests; mod prefetch; use login::client; use session::sign_in;
use akula_music::direct_ipc::{Command,Status};
#[derive(Clone,Copy,PartialEq,Eq)] pub(super) enum Start{Restore,Login,Forget}
pub(super) enum Request{Search(String),Play{track_id:String,duration_ms:u64,next_track:Option<String>},Audio{command:Command,next_track:Option<String>},DiscardPrefetch,Logout}
pub(super) enum Reply{
    Code(String),Login(Result<Option<(Account,bool)>,Error>),Search(Result<SearchResults,Error>),
    Playback(Result<Status,Error>),Logout(Result<(),Error>),Forgot(Result<(),Error>),Discarded,Disconnected,
}

pub(super) struct Job{
    request:SyncSender<Request>,reply:Receiver<Reply>,cancel:Arc<AtomicBool>,
}
impl Job{
    pub(super) fn start(mode:Start)->Result<Self,()>{
        let lease=Lease::acquire()?;
        let (request,input)=mpsc::sync_channel(1);
        let (output,reply)=mpsc::sync_channel(2);
        let cancel=Arc::new(AtomicBool::new(false));let flag=cancel.clone();
        thread::Builder::new().name("akula-yandex-music".into()).spawn(move||{
            let _lease=lease;
            run(&input,&output,&flag,mode);
        }).map_err(|_|())?;
        Ok(Self{request,reply,cancel})
    }
    pub(super) fn send(&self,request:Request)->bool{self.request.try_send(request).is_ok()}
    pub(super) fn poll(&self)->Option<Reply>{
        match self.reply.try_recv(){
            Ok(reply)=>Some(reply),Err(TryRecvError::Empty)=>None,Err(TryRecvError::Disconnected)=>Some(Reply::Disconnected),
        }
    }
}
impl Drop for Job{fn drop(&mut self){self.cancel.store(true,Ordering::Release);}}
fn run(input:&Receiver<Request>,output:&SyncSender<Reply>,cancel:&AtomicBool,mode:Start){
    if mode==Start::Forget{let _=output.send(Reply::Forgot(session::forget()));return;}
    let client=match client(){Ok(c)=>c,Err(e)=>{let _=output.send(Reply::Login(Err(e)));return;}};
    let (account,session,remembered)=match sign_in(&client,output,cancel,mode){
        Ok(Some(value))=>value,Ok(None)=>{let _=output.send(Reply::Login(Ok(None)));return;},
        Err(e)=>{let _=output.send(Reply::Login(Err(e)));return;}
    };
    if output.send(Reply::Login(Ok(Some((account,remembered))))).is_err(){return;}
    requests::serve(client,session,input,output,cancel);
}
