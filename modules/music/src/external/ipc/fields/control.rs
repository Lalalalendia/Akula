use super::{Decoder,invalid};
use super::super::super::{Control,modes::{ModeRequest,RepeatMode}};
use std::io;

impl Decoder<'_> {
    pub(in super::super) fn control(&mut self)->io::Result<Control> {
        Ok(match self.byte()? {
            0=>Control::Play,1=>Control::Pause,2=>Control::Next,3=>Control::Previous,
            4=>Control::SeekMs(u64::from_le_bytes(self.array()?)),
            5=>Control::Mode(ModeRequest::Shuffle(false)),
            6=>Control::Mode(ModeRequest::Shuffle(true)),
            7=>Control::Mode(ModeRequest::Repeat(RepeatMode::Off)),
            8=>Control::Mode(ModeRequest::Repeat(RepeatMode::Track)),
            9=>Control::Mode(ModeRequest::Repeat(RepeatMode::List)),
            _=>return Err(invalid("unknown music control")),
        })
    }
}
pub(in super::super) fn control(out:&mut Vec<u8>,value:Control) {
    out.push(match value {
        Control::Play=>0,Control::Pause=>1,Control::Next=>2,Control::Previous=>3,
        Control::SeekMs(_)=>4,
        Control::Mode(ModeRequest::Shuffle(false))=>5,
        Control::Mode(ModeRequest::Shuffle(true))=>6,
        Control::Mode(ModeRequest::Repeat(RepeatMode::Off))=>7,
        Control::Mode(ModeRequest::Repeat(RepeatMode::Track))=>8,
        Control::Mode(ModeRequest::Repeat(RepeatMode::List))=>9,
    });
    if let Control::SeekMs(ms)=value {out.extend(ms.to_le_bytes());}
}
