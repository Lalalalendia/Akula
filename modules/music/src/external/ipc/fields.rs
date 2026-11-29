//! Bounded UTF-8 fields and strictly decoded scalars; never allocate using unchecked lengths.
use super::frame::invalid;
use super::super::{Capabilities, Control, MediaStatus, MAX_SESSIONS, ProbeError};
use std::io;

const MAX_CHARS: usize = 512;
const MAX_STRING: usize = MAX_CHARS * 4;
const PLAYBACK: [&str; 7] = ["unknown", "playing", "paused", "stopped", "opened", "changing", "closed"];

pub(super) struct Decoder<'a>(pub(super) &'a [u8]);

impl Decoder<'_> {
    fn bytes(&mut self, n: usize) -> io::Result<&[u8]> {
        if n > self.0.len() { return Err(invalid("truncated music IPC field")); }
        let (value, tail) = self.0.split_at(n);
        self.0 = tail;
        Ok(value)
    }
    pub(super) fn array<const N: usize>(&mut self) -> io::Result<[u8; N]> {
        Ok(self.bytes(N)?.try_into().unwrap())
    }
    pub(super) fn byte(&mut self) -> io::Result<u8> { Ok(self.array::<1>()?[0]) }
    pub(super) fn id(&mut self) -> io::Result<u64> {
        let id = u64::from_le_bytes(self.array()?);
        if id == 0 { return Err(invalid("zero music IPC revision")); }
        Ok(id)
    }
    pub(super) fn boolean(&mut self) -> io::Result<bool> {
        match self.byte()? { 0 => Ok(false), 1 => Ok(true), _ => Err(invalid("invalid boolean")) }
    }
    fn string(&mut self) -> io::Result<String> {
        let n = u16::from_le_bytes(self.array()?) as usize;
        if n > MAX_STRING { return Err(invalid("oversized music IPC string")); }
        let value = std::str::from_utf8(self.bytes(n)?).map_err(|_| invalid("invalid UTF-8"))?;
        if value.chars().count() > MAX_CHARS { return Err(invalid("oversized music IPC text")); }
        Ok(value.to_owned())
    }
    pub(super) fn names(&mut self) -> io::Result<Vec<String>> {
        let n = self.byte()? as usize;
        if n > MAX_SESSIONS { return Err(invalid("oversized music IPC catalog")); }
        (0..n).map(|_| self.string()).collect()
    }
    pub(super) fn control(&mut self) -> io::Result<Control> {
        Ok(match self.byte()? {
            0 => Control::Play, 1 => Control::Pause, 2 => Control::Next, 3 => Control::Previous,
            4 => Control::SeekMs(u64::from_le_bytes(self.array()?)),
            _ => return Err(invalid("unknown music control")),
        })
    }
    pub(super) fn status(&mut self) -> io::Result<MediaStatus> {
        let (source, title, artist, album) = (self.string()?, self.string()?, self.string()?, self.string()?);
        let playback = *PLAYBACK.get(self.byte()? as usize).ok_or_else(|| invalid("invalid playback state"))?;
        let (position_ticks, min_seek_ticks, max_seek_ticks) =
            (i64::from_le_bytes(self.array()?), i64::from_le_bytes(self.array()?), i64::from_le_bytes(self.array()?));
        let mask = self.byte()?;
        if mask & !31 != 0 { return Err(invalid("unknown music capability")); }
        let capabilities = Capabilities {
            play: mask & 1 != 0, pause: mask & 2 != 0, next: mask & 4 != 0,
            previous: mask & 8 != 0, seek: mask & 16 != 0,
        };
        Ok(MediaStatus { source, title, artist, album, playback, position_ticks, min_seek_ticks, max_seek_ticks, capabilities })
    }
    pub(super) fn error(&mut self) -> io::Result<ProbeError> {
        Ok(match self.byte()? {
            0 => ProbeError::TooManySessions, 1 => ProbeError::InvalidSelection, 2 => ProbeError::NoSelection,
            3 => ProbeError::SessionGone, 4 => ProbeError::Unsupported, 5 => ProbeError::InvalidSeek,
            _ => return Err(invalid("unknown music error")),
        })
    }
    pub(super) fn finish(self) -> io::Result<()> {
        if self.0.is_empty() { Ok(()) } else { Err(invalid("trailing music IPC bytes")) }
    }
}

pub(super) fn id(out: &mut Vec<u8>, value: u64) -> io::Result<()> {
    if value == 0 { return Err(invalid("zero music IPC revision")); }
    out.extend(value.to_le_bytes()); Ok(())
}
fn string(out: &mut Vec<u8>, value: &str) -> io::Result<()> {
    if value.len() > MAX_STRING || value.chars().count() > MAX_CHARS {
        return Err(invalid("oversized music IPC text"));
    }
    out.extend((value.len() as u16).to_le_bytes());
    out.extend(value.as_bytes()); Ok(())
}
pub(super) fn names(out: &mut Vec<u8>, names: &[String]) -> io::Result<()> {
    if names.len() > MAX_SESSIONS { return Err(invalid("oversized music IPC catalog")); }
    out.push(names.len() as u8);
    for name in names { string(out, name)?; }
    Ok(())
}
pub(super) fn control(out: &mut Vec<u8>, value: Control) {
    out.push(match value {
        Control::Play => 0, Control::Pause => 1, Control::Next => 2,
        Control::Previous => 3, Control::SeekMs(_) => 4,
    });
    if let Control::SeekMs(ms) = value { out.extend(ms.to_le_bytes()); }
}
pub(super) fn status(out: &mut Vec<u8>, value: &MediaStatus) -> io::Result<()> {
    for s in [&value.source, &value.title, &value.artist, &value.album] { string(out, s)?; }
    let playback = PLAYBACK.iter().position(|&s| s == value.playback)
        .ok_or_else(|| invalid("invalid playback state"))?;
    out.push(playback as u8);
    for ticks in [value.position_ticks, value.min_seek_ticks, value.max_seek_ticks] {
        out.extend(ticks.to_le_bytes());
    }
    let c = value.capabilities;
    out.push(u8::from(c.play) | u8::from(c.pause) << 1 | u8::from(c.next) << 2 |
        u8::from(c.previous) << 3 | u8::from(c.seek) << 4);
    Ok(())
}
pub(super) fn error(out: &mut Vec<u8>, value: ProbeError) {
    out.push(match value {
        ProbeError::TooManySessions => 0, ProbeError::InvalidSelection => 1, ProbeError::NoSelection => 2,
        ProbeError::SessionGone => 3, ProbeError::Unsupported => 4, ProbeError::InvalidSeek => 5,
    });
}
