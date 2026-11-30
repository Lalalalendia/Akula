use super::{Decoder,invalid,string,artwork};
use super::super::super::{Capabilities,MediaStatus,TrackTiming};
use std::io;
const PLAYBACK: [&str; 7] = ["unknown", "playing", "paused", "stopped", "opened", "changing", "closed"];

impl Decoder<'_> {
    pub(in super::super) fn status(&mut self) -> io::Result<MediaStatus> {
        let (source, title, artist, album) = (self.string()?, self.string()?, self.string()?, self.string()?);
        let playback = *PLAYBACK.get(self.byte()? as usize).ok_or_else(|| invalid("invalid playback state"))?;
        let (position_ticks, min_seek_ticks, max_seek_ticks) =
            (i64::from_le_bytes(self.array()?), i64::from_le_bytes(self.array()?), i64::from_le_bytes(self.array()?));
        let start=i64::from_le_bytes(self.array()?);
        let end=i64::from_le_bytes(self.array()?);
        let track_timing=if (start,end)==(0,0){None}
            else{Some(TrackTiming::new(start,end).ok_or_else(||invalid("invalid media-item timestamps"))?)};
        let artwork=artwork::read(self)?; let mask = self.byte()?;
        if mask & !31 != 0 { return Err(invalid("unknown music capability")); }
        let capabilities = Capabilities {
            play: mask & 1 != 0, pause: mask & 2 != 0, next: mask & 4 != 0,
            previous: mask & 8 != 0, seek: mask & 16 != 0,
        };
        Ok(MediaStatus { source, title, artist, album, playback, position_ticks, min_seek_ticks, max_seek_ticks, capabilities, track_timing, artwork })
    }
}

pub(in super::super) fn status(out: &mut Vec<u8>, value: &MediaStatus) -> io::Result<()> {
    for s in [&value.source, &value.title, &value.artist, &value.album] { string(out, s)?; }
    let playback = PLAYBACK.iter().position(|&s| s == value.playback)
        .ok_or_else(|| invalid("invalid playback state"))?;
    out.push(playback as u8);
    for ticks in [value.position_ticks, value.min_seek_ticks, value.max_seek_ticks] {
        out.extend(ticks.to_le_bytes());
    }
    let (start,end)=value.track_timing.map(TrackTiming::bounds).unwrap_or((0,0));
    out.extend(start.to_le_bytes());out.extend(end.to_le_bytes());
    artwork::write(out,value.artwork.as_ref()); let c = value.capabilities;
    out.push(u8::from(c.play) | u8::from(c.pause) << 1 | u8::from(c.next) << 2 |
        u8::from(c.previous) << 3 | u8::from(c.seek) << 4);
    Ok(())
}
