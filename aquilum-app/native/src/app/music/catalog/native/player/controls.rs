use super::{Page,position};
use super::super::{Action,Command};
use super::super::super::super::layout::label;
use akula_music::{direct_ipc::Phase,playback::Repeat};
use crate::{i18n::t,ui::handle::Handle};
use masonry::widgets::Flex;
impl Page {
    pub(in super::super) fn controls(&mut self,mut body:Flex)->Flex{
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
                    body=body.with_fixed(self.button("musicNative.previousTrack",Action::Previous,false));
                    if self.queue.as_ref().is_some_and(|q|q.has_next()){
                        body=body.with_fixed(self.button("musicNative.nextTrack",Action::Next,false));
                    }
                    body=body.with_fixed(self.button("musicNative.back15",Action::Skip(-15_000),false))
                        .with_fixed(self.button("musicNative.forward15",Action::Skip(15_000),false));
                }
            }
            body=body.with_fixed(self.button("musicNative.stop",Action::Audio(Command::Stop),false));
        }
        if let Some(q)=self.queue.as_ref(){
            let repeat=match q.repeat(){Repeat::Off=>"musicNative.repeatOff",Repeat::One=>"musicNative.repeatOne",Repeat::All=>"musicNative.repeatAll"};
            let shuffle=if q.shuffled(){"musicNative.shuffleOn"}else{"musicNative.shuffleOff"};
            body=body.with_fixed(self.button(repeat,Action::RepeatMode,false))
                .with_fixed(self.button(shuffle,Action::ShuffleMode,false));
        }
        if let Some(q)=self.queue.as_ref().filter(|q|q.preview_available()){
            body=body.with_fixed(label(&t("musicNative.upNext")));
            for title in q.upcoming(){body=body.with_fixed(label(title));}
        }
        body
    }
}
