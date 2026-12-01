//! Network/control owner. One current helper and at most one future MP3.
use super::{Request,Reply,Command,Status,Error,SearchResults};
use super::{playback::{Playback,Prepared},prefetch::{self,Prefetch},session::{fresh,sign_out}};
use aquilum_core::music_catalog::yandex::{Client,Session,SearchKind};
use akula_music::direct_ipc::{Phase,MAX_DURATION};
use std::{sync::{Arc,atomic::{AtomicBool,Ordering},mpsc::{Receiver,SyncSender}},time::Duration};

struct Owner{
    // Struct fields drop in declaration order: audio before prefetch, then credentials.
    audio:Option<Playback>,prefetch:Option<Prefetch>,replay:Option<(String,Prepared)>,client:Arc<Client>,session:Arc<Session>,
    next:Option<String>,current:Option<String>,duration_ms:u64,
}
impl Owner{
    fn clear_prefetch(&mut self){drop(self.prefetch.take());self.replay=None;self.next=None;}
    fn fresh(&mut self)->Result<(),Error>{
        let session=Arc::get_mut(&mut self.session).ok_or(Error::Io)?;
        fresh(&self.client,session)
    }
    fn search(&mut self,query:&str)->Result<SearchResults,Error>{
        self.clear_prefetch();self.fresh()?;
        self.client.search(&self.session,query,SearchKind::All,0)
    }
    fn play(&mut self,id:String,duration_ms:u64,next:Option<String>,cancel:&AtomicBool)->Result<Status,Error>{
        self.audio=None;
        self.next=None;
        if !(1..=MAX_DURATION).contains(&duration_ms){self.clear_prefetch();return Err(Error::InvalidTrack);}
        let replay=self.replay.take().filter(|(track,_)|track==&id).map(|(_,prepared)|prepared);
        let cached=self.prefetch.take().and_then(|flight|flight.take(&id,cancel)).transpose()?.or(replay);
        if cancel.load(Ordering::Acquire){return Err(Error::Cancelled);}
        // Never reuse a speculative grant after expiry. Joining the flight
        // also restores exclusive ownership for refresh-token rotation.
        let expired=self.session.expires_after().is_zero();
        self.fresh()?;
        let prepared=match cached{
            Some(cache) if !expired=>cache,
            _=>Prepared::load(&self.client,&self.session,&id,cancel)?,
        };
        let (audio,status)=Playback::start(prepared,duration_ms,cancel)?;
        self.duration_ms=duration_ms;
        self.next=next;self.current=Some(id);
        self.audio=Some(audio);self.finish_audio(status);
        Ok(status)
    }
    fn command(&mut self,command:Command,next:Option<String>,cancel:&AtomicBool)->Result<Status,Error>{
        if command==Command::Stop{self.cancel_prefetch();}else{self.update_next(next);}
        let result=self.audio.as_mut().ok_or(Error::StreamUnavailable).and_then(|a|a.command(command,cancel));
        match result{
            Ok(s)=>{
                self.finish_audio(s);
                if matches!(s.phase,Phase::Stopped|Phase::Failed){self.cancel_prefetch();}
                if command==Command::Status&&prefetch::eligible(s,self.duration_ms)
                    &&self.prefetch.is_none()&&!cancel.load(Ordering::Acquire)
                    &&self.session.expires_after()>Duration::from_secs(60)
                    && let Some(id)=self.next.as_ref().filter(|id|Some(*id)!=self.current.as_ref()){
                        self.prefetch=Some(Prefetch::start(self.client.clone(),self.session.clone(),id.clone()));
                    }
            }
            Err(_)=>{self.audio=None;self.cancel_prefetch();}
        }
        result
    }
    fn update_next(&mut self,next:Option<String>){
        self.next=next;
        if let Some(flight)=&self.prefetch && flight.obsolete(self.next.as_deref()){
            flight.cancel();
            if flight.finished(){self.prefetch=None;}
        }
    }
    fn finish_audio(&mut self,status:Status){
        if !status.joined{return;}
        if let Some(audio)=self.audio.take(){
            if status.phase==Phase::Ended&&self.next.is_some()&&self.next==self.current{
                // No second copy of the current track: reuse its prepared
                // file only after the actual helper reports terminal cleanup.
                if let Some(id)=self.current.clone(){self.replay=Some((id,audio.into_prepared()));}
            }
        }
    }
    fn cancel_prefetch(&mut self){
        self.next=None;self.replay=None;
        if let Some(flight)=&self.prefetch{flight.cancel();}
    }
}
pub(super) fn serve(client:Client,session:Session,input:&Receiver<Request>,output:&SyncSender<Reply>,cancel:&AtomicBool){
    let mut owner=Owner{client:Arc::new(client),session:Arc::new(session),prefetch:None,replay:None,next:None,current:None,duration_ms:0,audio:None};
    while !cancel.load(Ordering::Acquire){
        let Ok(request)=input.recv() else{return;};
        if cancel.load(Ordering::Acquire){return;}
        let reply=match request{
            Request::Search(query)=>Reply::Search(owner.search(&query)),
            Request::Play{track_id,duration_ms,next_track}=>Reply::Playback(owner.play(track_id,duration_ms,next_track,cancel)),
            Request::Audio{command,next_track}=>Reply::Playback(owner.command(command,next_track,cancel)),
            Request::DiscardPrefetch=>{owner.clear_prefetch();Reply::Discarded}
            Request::Logout=>{
                owner.audio=None;owner.clear_prefetch();
                let _=output.send(Reply::Logout(logout(owner)));return;
            }
        };
        if output.send(reply).is_err(){return;}
        // Do not delay the stop reply behind a cancelled network transfer.
        if owner.audio.is_none()&&owner.next.is_none(){owner.clear_prefetch();}
    }
}

fn logout(owner:Owner)->Result<(),Error>{
    let session=Arc::try_unwrap(owner.session).map_err(|_|Error::Io)?;
    sign_out(&owner.client,session)
}
