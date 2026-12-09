use super::{Probe,Result,MediaStatus,capabilities,text,modes};
use super::super::TrackTiming;
use windows::Media::Control::GlobalSystemMediaTransportControlsSessionPlaybackStatus as Status;

impl Probe {
    pub fn status(&self)->Result<MediaStatus> {
        let s=self.current()?;
        let info=s.GetPlaybackInfo()?;let timeline=s.GetTimelineProperties()?;
        let props=s.TryGetMediaPropertiesAsync()?.join()?;
        let playback=playback_label(info.PlaybackStatus()?);
        let mut status=MediaStatus{source:text(&s.SourceAppUserModelId()?.to_string()),
            title:text(&props.Title()?.to_string()),artist:text(&props.Artist()?.to_string()),
            album:text(&props.AlbumTitle()?.to_string()),playback,
            position_ticks:timeline.Position()?.Duration,min_seek_ticks:timeline.MinSeekTime()?.Duration,
            max_seek_ticks:timeline.MaxSeekTime()?.Duration,capabilities:capabilities(s)?,
            track_timing:timeline.StartTime().ok().zip(timeline.EndTime().ok()).and_then(|(a,b)|TrackTiming::new(a.Duration,b.Duration)),artwork:None,modes:modes::snapshot(&info).unwrap_or_default()};
        status.artwork=self.artwork.borrow_mut().get(&status,&props);
        Ok(status)
    }
}

fn playback_label(status:Status)->&'static str {
    match status {
        Status::Playing=>"playing",Status::Paused=>"paused",Status::Stopped=>"stopped",
        Status::Opened=>"opened",Status::Changing=>"changing",Status::Closed=>"closed",_=>"unknown",
    }
}
