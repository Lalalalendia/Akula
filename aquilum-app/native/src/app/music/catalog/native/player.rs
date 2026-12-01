use super::{Page,Request,Command,Status,error_key,Pending,Queue};
use super::queue::Selection;
mod controls; mod transition; mod modes;
use akula_music::direct_ipc::Phase;
use aquilum_core::music_catalog::yandex::Error;
use crate::ui::widgets::Label;
use masonry::app::RenderRoot;
use std::time::{Duration,Instant};

impl Page{
    pub(super) fn clear_playback(&mut self){self.queue=None;self.clear_current();}
    fn clear_current(&mut self){self.current=None;self.current_duration_ms=0;self.playback=None;self.next_status=None;self.queued_audio=None;self.position=None;self.stop_requested=false;}
    pub(super) fn play(&mut self,index:usize){
        if self.current.is_some()||self.account.is_none(){return;}
        let Some(rows)=self.result.as_ref().and_then(|r|r.tracks.as_ref()).map(|p|p.rows.as_slice()) else{return;};
        let Some(queue)=Queue::from_results(rows,index) else{return;};
        let Some(track)=queue.current() else{return;};
        self.queue=Some(queue);self.launch(track);
    }
    fn launch(&mut self,track:Selection){
        self.clear_current();
        self.current=Some(track.title);self.current_duration_ms=track.duration_ms;
        let next_track=self.queue.as_ref().and_then(Queue::next_id);
        self.send(Request::Play{track_id:track.id,duration_ms:track.duration_ms,next_track},"musicNative.buffering");
    }
    pub(super) fn audio(&mut self,command:Command){self.enqueue(Pending::Audio(command));}
    pub(super) fn skip(&mut self,delta:i64){
        if let Some(s)=self.playback{
            self.audio(Command::Seek(skip_target(s.position_ms,self.current_duration_ms,delta)));
        }
    }
    pub(super) fn complete_playback(&mut self,root:&mut RenderRoot,result:Result<Status,Error>,now:Instant)->bool{
        match result{
            Err(e)=>{if matches!(e,Error::AccessExpired|Error::AccessDenied|Error::WrongClient|Error::CredentialStore){self.reset();}else{self.clear_playback();}self.message=error_key(e);true}
            Ok(status) if status.joined=>{
                if self.finish_track(status){return true;}
                let stopped=self.stop_requested;self.clear_playback();self.message=match status.phase{
                    Phase::Ended if stopped=>"musicNative.stopped",Phase::Ended=>"musicNative.ended",Phase::Stopped=>"musicNative.stopped",_=>"musicNative.failed"};
                true
            }
            Ok(status)=>{
                let old=self.playback.replace(status);
                self.next_status=Some(now+Duration::from_millis(300));
                let same=old.is_some_and(|s|s.phase==status.phase&&s.pending==status.pending&&s.accepted==status.accepted);
                self.message=if !status.accepted{"musicNative.notReady"}else{match status.phase{
                    Phase::Playing=>"musicNative.playing",Phase::Paused=>"musicNative.paused",
                    Phase::Loading=>"musicNative.buffering",_=>"musicNative.stopping"}};
                if !status.terminal() && let Some(action)=self.queued_audio.take(){
                    if self.dispatch_pending(action)||self.current.is_none(){return true;}
                }
                if same && let Some(handle)=self.position{
                    let text=position(status,self.current_duration_ms);handle.edit(root,|mut w|Label::set_text(&mut w,&text));false
                }else{true}
            }
        }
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
