//! One outstanding worker request. A stop cannot be overwritten by navigation.
use super::{Page,Pending,Command,Request,Status};
impl Page{
    pub(in super::super) fn navigate(&mut self,previous:bool)->bool{
        self.enqueue(if previous{Pending::Previous}else{Pending::Next})
    }
    pub(super) fn enqueue(&mut self,action:Pending)->bool{
        if self.current.is_none()||self.playback.is_none(){return false;}
        if self.stop_requested{return false;}
        self.stop_requested=action==Pending::Audio(Command::Stop);
        if self.due.is_some()||self.playback.is_some_and(|s|s.terminal()){
            self.queued_audio=Some(Pending::merge(self.queued_audio,action));false
        }else{self.dispatch_pending(action)}
    }
    pub(super) fn dispatch_pending(&mut self,action:Pending)->bool{
        match action{
            Pending::Audio(command)=>{self.send_audio(command);false}
            Pending::Next=>{
                if let Some(track)=self.queue.as_mut().filter(|q|q.has_next()).and_then(|q|q.next()){self.launch(track);true}else{false}
            }
            Pending::Previous=>{
                let Some(status)=self.playback else{return false;};
                if status.position_ms>4_000||!self.queue.as_ref().is_some_and(|q|q.has_previous()){
                    self.send_audio(Command::Seek(0));false
                }else if let Some(track)=self.queue.as_mut().and_then(|q|q.previous()){
                    self.launch(track);true
                }else{false}
            }
        }
    }
    /// Only a joined natural end may advance without user action. A stop,
    /// failure or dropped session must not launch another track.
    pub(super) fn finish_track(&mut self,status:Status)->bool{
        let pending=self.queued_audio.take();
        let track=Pending::after_join(status,pending,self.stop_requested)
            .and_then(|action|self.queue.as_mut().and_then(|q|match (action,pending){
                (Pending::Previous,_)=>q.previous(),
                (Pending::Next,Some(Pending::Next))=>q.next(),
                _=>q.natural_end(),
            }));
        if let Some(track)=track{self.launch(track);true}else{
            if status.phase==akula_music::direct_ipc::Phase::Ended{self.send(Request::DiscardPrefetch,self.message);}
            false
        }
    }
}
