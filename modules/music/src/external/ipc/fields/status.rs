use super::{Decoder,invalid,string,artwork,flags};
use super::super::super::{MediaStatus,TrackTiming};
use std::io;
const PLAYBACK: [&str; 7] = ["unknown", "playing", "paused", "stopped", "opened", "changing", "closed"];

impl Decoder<'_> {
    pub(in super::super) fn status(&mut self) -> io::Result<MediaStatus> {
        let (source, title, artist, album) = (self.string()?, self.string()?, self.string()?, self.string()?);
        let playback = *PLAYBACK.get(self.byte()? as usize).ok_or_else(|| invalid("invalid playback state"))?;
        let modes=flags::read_modes(self)?;
        let (position_ticks, min_seek_ticks, max_seek_ticks) =
            (i64::from_le_bytes(self.array()?), i64::from_le_bytes(self.array()?), i64::from_le_bytes(self.array()?));
        let start=i64::from_le_bytes(self.array()?);
        let end=i64::from_le_bytes(self.array()?);
        let track_timing=if (start,end)==(0,0){None}
            else{Some(TrackTiming::new(start,end).ok_or_else(||invalid("invalid media-item timestamps"))?)};
        let artwork=artwork::read(self)?; let capabilities=flags::read_capabilities(self)?;
        Ok(MediaStatus { source, title, artist, album, playback, position_ticks, min_seek_ticks, max_seek_ticks, capabilities, track_timing, artwork,modes })
    }
}

pub(in super::super) fn status(out: &mut Vec<u8>, value: &MediaStatus) -> io::Result<()> {
    for s in [&value.source, &value.title, &value.artist, &value.album] { string(out, s)?; }
    let playback = PLAYBACK.iter().position(|&s| s == value.playback)
        .ok_or_else(|| invalid("invalid playback state"))?;
    out.push(playback as u8);flags::write_modes(out,value.modes);
    for ticks in [value.position_ticks, value.min_seek_ticks, value.max_seek_ticks] {
        out.extend(ticks.to_le_bytes());
    }
    let (start,end)=value.track_timing.map(TrackTiming::bounds).unwrap_or((0,0));
    out.extend(start.to_le_bytes());out.extend(end.to_le_bytes());
    artwork::write(out,value.artwork.as_ref());flags::write_capabilities(out,value.capabilities);
    Ok(())
}
