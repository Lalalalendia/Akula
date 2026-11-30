//! Explicit external media session selection; no claim of rendered audio.
use std::fmt; pub mod ipc; pub mod observation; pub mod worker;
pub const MAX_SESSIONS: usize = 64;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ProbeError {
    TooManySessions,
    InvalidSelection,
    NoSelection,
    SessionGone,
    Unsupported,
    InvalidSeek,
}
impl fmt::Display for ProbeError {
    fn fmt(&self,f:&mut fmt::Formatter<'_>)->fmt::Result {write!(f,"{self:?}")}
}
impl std::error::Error for ProbeError {}

/// Index is valid only for the last explicit listing. Never fall back to
/// the OS's current media session or another session with the same app ID.
pub struct Selection<T> {
    rows: Vec<T>,
    chosen: Option<usize>,
}
impl<T: Eq> Selection<T> {
    pub fn new()->Self {Self{rows:Vec::new(),chosen:None}}
    pub fn unselect(&mut self) {self.chosen=None;}
    pub fn clear(&mut self) {self.rows.clear();self.chosen=None;}
    pub fn replace(&mut self,rows:Vec<T>)->Result<(),ProbeError> {
        self.clear();
        if rows.len()>MAX_SESSIONS {return Err(ProbeError::TooManySessions);}
        self.rows=rows;
        Ok(())
    }
    pub fn choose(&mut self,index:usize)->Result<(),ProbeError> {
        self.chosen=None;
        if index>=self.rows.len() {return Err(ProbeError::InvalidSelection);}
        self.chosen=Some(index);
        Ok(())
    }
    /// Require one exact matching object, not just its app name.
    pub fn live<'a>(&'a self,live:&[T])->Result<&'a T,ProbeError> {
        let i=self.chosen.ok_or(ProbeError::NoSelection)?;
        let item=self.rows.get(i).ok_or(ProbeError::NoSelection)?;
        if live.len()>MAX_SESSIONS {return Err(ProbeError::TooManySessions);}
        if live.iter().filter(|v|*v==item).count()!=1 {return Err(ProbeError::SessionGone);}
        Ok(item)
    }
}
impl<T:Eq> Default for Selection<T> {fn default()->Self {Self::new()}}

#[derive(Clone,Copy,Debug,Eq,PartialEq)]
pub enum Control {Play,Pause,Next,Previous,SeekMs(u64)}
#[derive(Clone,Copy,Debug,Default,Eq,PartialEq)]
pub struct Capabilities {
    pub play:bool,pub pause:bool,pub next:bool,pub previous:bool,pub seek:bool,
}
impl Capabilities {
    pub fn permits(self,c:Control)->bool {
        match c {Control::Play=>self.play,Control::Pause=>self.pause,
            Control::Next=>self.next,Control::Previous=>self.previous,Control::SeekMs(_)=>self.seek}
    }
}
/// GSMTC timestamps are 100-ns ticks. Reject overflow and unsupported
/// seek ranges instead of clamping to a different position.
pub fn seek_ticks(ms:u64,min:i64,max:i64)->Result<i64,ProbeError> {
    let ticks=ms.checked_mul(10_000).and_then(|v|i64::try_from(v).ok()).ok_or(ProbeError::InvalidSeek)?;
    if min<0 || max<=min || ticks<min || ticks>max {return Err(ProbeError::InvalidSeek);}
    Ok(ticks)
}

#[derive(Clone, Debug, Eq, PartialEq)]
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
