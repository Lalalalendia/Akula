//! Synchronous diagnostic only. Run in a separate console process, not UI.
use super::{Capabilities,Control,MAX_SESSIONS,ProbeError,Selection,seek_ticks};
use std::{marker::PhantomData,rc::Rc};
use windows::{
    Media::Control::{
        GlobalSystemMediaTransportControlsSession as Session,
        GlobalSystemMediaTransportControlsSessionManager as Manager,
        GlobalSystemMediaTransportControlsSessionPlaybackStatus as Status,
    },
    Win32::System::WinRT::{RoInitialize,RoUninitialize,RO_INIT_MULTITHREADED},
};

pub type Result<T> = std::result::Result<T,Box<dyn std::error::Error>>;

struct Apartment(PhantomData<Rc<()>>);
impl Apartment {
    fn enter()->Result<Self> {
        // WinRT references stay on this owner; matching uninitialization last.
        unsafe{RoInitialize(RO_INIT_MULTITHREADED)?};
        Ok(Self(PhantomData))
    }
}
impl Drop for Apartment {fn drop(&mut self){unsafe{RoUninitialize()}}}

#[derive(Debug)]
pub struct MediaStatus {
    pub source:String,
    pub title:String,
    pub artist:String,
    pub album:String,
    pub playback:&'static str,
    pub position_ticks:i64,
    pub min_seek_ticks:i64,
    pub max_seek_ticks:i64,
    pub capabilities:Capabilities,
}

pub struct Probe {
    selected:Selection<Session>,
    manager:Manager,
    _apartment:Apartment,
}
impl Probe {
    pub fn open()->Result<Self> {
        let apartment=Apartment::enter()?;
        let manager=Manager::RequestAsync()?.join()?;
        Ok(Self{selected:Selection::new(),manager,_apartment:apartment})
    }
    fn enumerate(&self)->Result<Vec<Session>> {
        let view=self.manager.GetSessions()?;
        let n=view.Size()? as usize;
        if n>MAX_SESSIONS {return Err(ProbeError::TooManySessions.into());}
        let mut rows=Vec::with_capacity(n);
        for i in 0..n {rows.push(view.GetAt(i as u32)?);}
        Ok(rows)
    }
    pub fn list(&mut self)->Result<Vec<String>> {
        self.selected.clear();
        let rows=self.enumerate()?;
        let mut names=Vec::with_capacity(rows.len());
        for s in &rows {names.push(text(&s.SourceAppUserModelId()?.to_string()));}
        self.selected.replace(rows)?;
        Ok(names)
    }
    pub fn unselect(&mut self) {self.selected.unselect();}
    pub fn select(&mut self,index:usize)->Result<MediaStatus> {
        self.selected.choose(index)?;
        let status=self.status();
        if status.is_err() {self.selected.unselect();}
        status
    }
    fn current(&self)->Result<&Session> {
        let live=self.enumerate()?;
        Ok(self.selected.live(&live)?)
    }
    pub fn status(&self)->Result<MediaStatus> {
        let s=self.current()?;
        let info=s.GetPlaybackInfo()?;
        let timeline=s.GetTimelineProperties()?;
        let props=s.TryGetMediaPropertiesAsync()?.join()?;
        let playback=match info.PlaybackStatus()? {
            Status::Playing=>"playing",Status::Paused=>"paused",Status::Stopped=>"stopped",
            Status::Opened=>"opened",Status::Changing=>"changing",Status::Closed=>"closed",_=>"unknown",
        };
        Ok(MediaStatus{source:text(&s.SourceAppUserModelId()?.to_string()),
            title:text(&props.Title()?.to_string()),artist:text(&props.Artist()?.to_string()),
            album:text(&props.AlbumTitle()?.to_string()),playback,
            position_ticks:timeline.Position()?.Duration,min_seek_ticks:timeline.MinSeekTime()?.Duration,
            max_seek_ticks:timeline.MaxSeekTime()?.Duration,capabilities:capabilities(s)?})
    }
    /// True means accepted by the external session, not that playback or a
    /// particular track was observed. Never retry a rejected command blindly.
    pub fn request(&self,command:Control)->Result<bool> {
        let s=self.current()?;
        if !capabilities(s)?.permits(command) {return Err(ProbeError::Unsupported.into());}
        let op=match command {
            Control::Play=>s.TryPlayAsync()?,Control::Pause=>s.TryPauseAsync()?,
            Control::Next=>s.TrySkipNextAsync()?,Control::Previous=>s.TrySkipPreviousAsync()?,
            Control::SeekMs(ms)=>{
                let t=s.GetTimelineProperties()?;
                let ticks=seek_ticks(ms,t.MinSeekTime()?.Duration,t.MaxSeekTime()?.Duration)?;
                s.TryChangePlaybackPositionAsync(ticks)?
            }
        };
        Ok(op.join()?)
    }
}
fn capabilities(s:&Session)->Result<Capabilities> {
    let c=s.GetPlaybackInfo()?.Controls()?;
    Ok(Capabilities{play:c.IsPlayEnabled()?,pause:c.IsPauseEnabled()?,
        next:c.IsNextEnabled()?,previous:c.IsPreviousEnabled()?,seek:c.IsPlaybackPositionEnabled()?})
}
fn text(s:&str)->String {s.chars().take(512).collect()}
