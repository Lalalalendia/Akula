//! Strict one-byte flags. Unknown shuffle/repeat never becomes off.
use super::{Decoder,invalid};
use super::super::super::{Capabilities,modes::{PlaybackModes,RepeatMode}};
use std::io;

pub(super) fn read_capabilities(r:&mut Decoder<'_>)->io::Result<Capabilities> {
    let mask=r.byte()?;
    if mask & !31 != 0 {return Err(invalid("unknown music capability"));}
    Ok(Capabilities{play:mask&1!=0,pause:mask&2!=0,next:mask&4!=0,
        previous:mask&8!=0,seek:mask&16!=0})
}
pub(super) fn write_capabilities(out:&mut Vec<u8>,c:Capabilities) {
    out.push(u8::from(c.play)|u8::from(c.pause)<<1|u8::from(c.next)<<2|
        u8::from(c.previous)<<3|u8::from(c.seek)<<4);
}
pub(super) fn read_modes(r:&mut Decoder<'_>)->io::Result<PlaybackModes> {
    let mask=r.byte()?;
    if mask&0xc0!=0 {return Err(invalid("unknown music mode flags"));}
    let shuffle=match mask&3 {
        0=>None,1=>Some(false),2=>Some(true),
        _=>return Err(invalid("invalid shuffle state")),
    };
    let repeat=match (mask>>2)&3 {
        0=>None,1=>Some(RepeatMode::Off),2=>Some(RepeatMode::Track),_=>Some(RepeatMode::List),
    };
    Ok(PlaybackModes{shuffle,repeat,can_shuffle:mask&16!=0,can_repeat:mask&32!=0})
}
pub(super) fn write_modes(out:&mut Vec<u8>,m:PlaybackModes) {
    let shuffle=match m.shuffle {None=>0,Some(false)=>1,Some(true)=>2};
    let repeat=match m.repeat {None=>0,Some(RepeatMode::Off)=>1,Some(RepeatMode::Track)=>2,Some(RepeatMode::List)=>3};
    out.push(shuffle|repeat<<2|u8::from(m.can_shuffle)<<4|u8::from(m.can_repeat)<<5);
}
