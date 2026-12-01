//! Single background owner: no credential material or network I/O in widgets.
use aquilum_core::music_catalog::{SearchResults,yandex::{Account,Error,SearchKind}};
use std::{sync::{Arc,atomic::{AtomicBool,Ordering},mpsc::{self,Receiver,SyncSender,TryRecvError}},thread};

static ACTIVE:AtomicBool=AtomicBool::new(false);
struct Lease;
impl Lease{
    fn acquire()->Result<Self,()>{
        ACTIVE.compare_exchange(false,true,Ordering::AcqRel,Ordering::Acquire).map(|_|Self).map_err(|_|())
    }
}
impl Drop for Lease{fn drop(&mut self){ACTIVE.store(false,Ordering::Release);}}
mod playback; mod login; use login::{client,login};
use akula_music::direct_ipc::{Command,Status};
pub(super) enum Request{Search(String),Play{track_id:String,duration_ms:u64},Audio(Command),Logout}
pub(super) enum Reply{
    Code(String),Login(Result<Account,Error>),Search(Result<SearchResults,Error>),
    Playback(Result<Status,Error>),Logout(Result<(),Error>),Disconnected,
}

pub(super) struct Job{
    request:SyncSender<Request>,reply:Receiver<Reply>,cancel:Arc<AtomicBool>,
}
impl Job{
    pub(super) fn start()->Result<Self,()>{
        let lease=Lease::acquire()?;
        let (request,input)=mpsc::sync_channel(1);
        let (output,reply)=mpsc::sync_channel(2);
        let cancel=Arc::new(AtomicBool::new(false));let flag=cancel.clone();
        thread::Builder::new().name("akula-yandex-music".into()).spawn(move||{
            let _lease=lease;
            run(&input,&output,&flag);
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
fn run(input:&Receiver<Request>,output:&SyncSender<Reply>,cancel:&AtomicBool){
    let client=match client(){Ok(c)=>c,Err(e)=>{let _=output.send(Reply::Login(Err(e)));return;}};
    let (account,mut session)=match login(&client,output,cancel){
        Ok(value)=>value,Err(e)=>{let _=output.send(Reply::Login(Err(e)));return;}
    };
    if output.send(Reply::Login(Ok(account))).is_err(){return;}
    let mut audio=None;
    while !cancel.load(Ordering::Acquire){
        let Ok(request)=input.recv() else{return;};
        if cancel.load(Ordering::Acquire){return;}
        let reply=match request{
            Request::Search(query)=>{
                let result=(||{
                    if session.expires_after().is_zero(){client.refresh(&mut session)?;}
                    client.search(&session,&query,SearchKind::All,0)
                })();
                Reply::Search(result)
            }
            Request::Play{track_id,duration_ms}=>{
                audio=None; // old helper and temp file are retired before next admission
                let result=(||{
                    if session.expires_after().is_zero(){client.refresh(&mut session)?;}
                    let (owner,status)=playback::Playback::start(&client,&session,&track_id,duration_ms,cancel)?;
                    if !status.joined{audio=Some(owner);}
                    Ok(status)
                })();
                Reply::Playback(result)
            }
            Request::Audio(command)=>{
                let result=audio.as_mut().ok_or(Error::StreamUnavailable).and_then(|owner|owner.command(command,cancel));
                if result.is_err()||result.as_ref().is_ok_and(|s|s.joined){audio=None;}
                Reply::Playback(result)
            }
            Request::Logout=>{drop(audio);let _=output.send(Reply::Logout(client.revoke(session)));return;}
        };
        if output.send(reply).is_err(){return;}
    }
}
