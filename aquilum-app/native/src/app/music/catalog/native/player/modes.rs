use super::{Page,Queue,Request,Command};
impl Page{
    pub(in super::super) fn change_mode(&mut self,repeat:bool)->bool{
        if self.stop_requested||self.playback.is_none_or(|s|s.terminal()){return false;}
        let Some(queue)=self.queue.as_mut() else{return false;};
        if repeat{queue.cycle_repeat();}else{queue.toggle_shuffle();}
        // In-flight status can finish. The next command carries the new
        // natural target, including an explicit None to discard old audio.
        if self.due.is_none(){self.send_audio(Command::Status);}
        true
    }
    pub(in super::super) fn send_audio(&mut self,command:Command){
        let next_track=self.queue.as_ref().and_then(Queue::next_id);
        self.send(Request::Audio{command,next_track},self.message);
    }
}
