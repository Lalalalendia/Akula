use super::{Page,Action,Request,Command,Status,error_key};
use akula_music::direct_ipc::{Phase,MAX_DURATION};
use aquilum_core::music_catalog::yandex::Error;
use super::super::super::layout::{label,safe};
use crate::ui::{handle::Handle,widgets::Label};
use masonry::{app::RenderRoot,widgets::Flex};
use std::time::{Duration,Instant};

impl Page{
    pub(super) fn clear_playback(&mut self){self.current=None;self.current_duration_ms=0;self.playback=None;self.next_status=None;self.queued_audio=None;self.position=None;}
    pub(super) fn play(&mut self,index:usize){
        if self.current.is_some()||self.account.is_none(){return;}
        let Some(track)=self.result.as_ref().and_then(|r|r.tracks.as_ref()).and_then(|p|p.rows.get(index)) else{return;};
        let Some(duration_ms)=track.duration_ms.filter(|ms|(1..=MAX_DURATION).contains(ms)) else{return;};
        if track.available==Some(false){return;}
        let id=track.id.clone();self.current=Some(safe(&track.title));self.current_duration_ms=duration_ms;
        self.send(Request::Play{track_id:id,duration_ms},"musicNative.buffering");
    }
    pub(super) fn audio(&mut self,command:Command){
        if self.current.is_none()||self.playback.is_none(){return;}
        if self.due.is_some(){
            if self.queued_audio!=Some(Command::Stop){self.queued_audio=Some(command);}
        }else{self.send(Request::Audio(command),self.message);}
    }
    pub(super) fn skip(&mut self,delta:i64){
        if let Some(s)=self.playback{
            self.audio(Command::Seek(skip_target(s.position_ms,self.current_duration_ms,delta)));
        }
    }
    pub(super) fn complete_playback(&mut self,root:&mut RenderRoot,result:Result<Status,Error>,now:Instant)->bool{
        match result{
            Err(e)=>{if matches!(e,Error::AccessExpired|Error::AccessDenied|Error::WrongClient|Error::CredentialStore){self.reset();}else{self.clear_playback();}self.message=error_key(e);true}
            Ok(status) if status.joined=>{
                self.clear_playback();self.message=match status.phase{
                    Phase::Ended=>"musicNative.ended",Phase::Stopped=>"musicNative.stopped",_=>"musicNative.failed"};
                true
            }
            Ok(status)=>{
                let old=self.playback.replace(status);
                self.next_status=Some(now+Duration::from_millis(300));
                let same=old.is_some_and(|s|s.phase==status.phase&&s.pending==status.pending&&s.accepted==status.accepted);
                self.message=if !status.accepted{"musicNative.notReady"}else{match status.phase{
                    Phase::Playing=>"musicNative.playing",Phase::Paused=>"musicNative.paused",
                    Phase::Loading=>"musicNative.buffering",_=>"musicNative.stopping"}};
                if let Some(command)=self.queued_audio.take(){
                    self.send(Request::Audio(command),self.message);
                    if self.current.is_none(){return true;}
                }
                if same && let Some(handle)=self.position{
                    let text=position(status,self.current_duration_ms);handle.edit(root,|mut w|Label::set_text(&mut w,&text));false
                }else{true}
            }
        }
    }
    pub(super) fn controls(&mut self,mut body:Flex)->Flex{
        let Some(title)=self.current.as_deref() else{return body;};
        body=body.with_fixed(label(title));
        if let Some(s)=self.playback{
            let time=label(&position(s,self.current_duration_ms));self.position=Some(Handle::of(&time));body=body.with_fixed(time);
            if !s.pending{
                match s.phase{
                    Phase::Playing=>body=body.with_fixed(self.button("musicNative.pause",Action::Audio(Command::Pause),true)),
                    Phase::Paused=>body=body.with_fixed(self.button("musicNative.resume",Action::Audio(Command::Resume),true)),
                    _=>{}
                }
                if matches!(s.phase,Phase::Playing|Phase::Paused){
                    body=body.with_fixed(self.button("musicNative.back15",Action::Skip(-15_000),false))
                        .with_fixed(self.button("musicNative.forward15",Action::Skip(15_000),false));
                }
            }
            body=body.with_fixed(self.button("musicNative.stop",Action::Audio(Command::Stop),false));
        }
        body
    }
}
fn position(s:Status,duration_ms:u64)->String{
    fn time(ms:u64)->String{let seconds=ms/1000;format!("{}:{:02}",seconds/60,seconds%60)}
    format!("{} / {}",time(s.position_ms),time(duration_ms))
}
fn skip_target(position_ms:u64,duration_ms:u64,delta:i64)->u64{
    position_ms.saturating_add_signed(delta).min(duration_ms)
}
#[cfg(test)]
mod tests{
    #[test] fn skip_uses_latest_position_and_clamps_to_track(){
        assert_eq!(super::skip_target(4_000,20_000,-15_000),0);
        assert_eq!(super::skip_target(6_000,20_000,15_000),20_000);
        assert_eq!(super::skip_target(23_000,90_000,15_000),38_000);
    }
}
