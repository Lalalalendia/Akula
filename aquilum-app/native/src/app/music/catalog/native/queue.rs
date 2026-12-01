//! Reuse the standalone Player's bounded queue reducer. Actual audio lives
//! in the admitted helper; only one track is handed over at a time.
use akula_music::{TrackKey,playback::{Player,Track,Repeat,MAX_UPCOMING},direct_ipc::{Command,MAX_DURATION,Phase,Status}};
use aquilum_core::music_catalog::Track as CatalogTrack;
use super::super::super::layout::safe;
use std::{collections::BTreeMap,num::NonZeroU64,sync::atomic::{AtomicU64,Ordering}};

pub(super) const MAX_VISIBLE:usize=25;
static OWNER:AtomicU64=AtomicU64::new(1);

#[derive(Clone,Copy,Debug,Eq,PartialEq)]
pub(super) enum Pending{Audio(Command),Next,Previous}
impl Pending{
    pub(super) fn merge(old:Option<Self>,new:Self)->Self{
        if old==Some(Self::Audio(Command::Stop)){Self::Audio(Command::Stop)}else{new}
    }
    pub(super) fn after_join(status:Status,pending:Option<Self>,stop_requested:bool)->Option<Self>{
        if stop_requested||!status.joined||status.phase!=Phase::Ended||pending==Some(Self::Audio(Command::Stop)){return None;}
        Some(if pending==Some(Self::Previous){Self::Previous}else{Self::Next})
    }
}
pub(super) struct Selection{pub id:String,pub title:String,pub duration_ms:u64}
pub(super) struct Queue{player:Player,titles:BTreeMap<TrackKey,(String,usize)>,repeat:Repeat,shuffled:bool}
pub(super) fn playable(track:&CatalogTrack)->bool{
    track.available!=Some(false)&&track.duration_ms.is_some_and(|ms|(1..=MAX_DURATION).contains(&ms))
}
impl Queue{
    pub(super) fn from_results(rows:&[CatalogTrack],start:usize)->Option<Self>{
        if start>=MAX_VISIBLE||!rows.get(start).is_some_and(playable){return None;}
        let owner=NonZeroU64::new(OWNER.try_update(Ordering::Relaxed,Ordering::Relaxed,|n|n.checked_add(1)).ok()?)?;
        let mut player=Player::new(owner);
        let mut queue=Vec::new();let mut titles=BTreeMap::new();
        // Start at the chosen track, then follow visible, playable search
        // results. Do not silently include hidden or duplicate entries.
        for row in rows.iter().take(MAX_VISIBLE).skip(start).filter(|row|playable(row)){
            let key=TrackKey::new("yandex",&row.id).ok()?;
            if titles.contains_key(&key){continue;}
            let track=Track::new(key.clone(),row.duration_ms?).ok()?;
            titles.insert(key,(safe(&row.title),queue.len()));queue.push(track);
        }
        player.replace(queue,0).ok()?;
        Some(Self{player,titles,repeat:Repeat::Off,shuffled:false})
    }
    pub(super) fn current(&self)->Option<Selection>{
        let track=self.player.current()?;
        Some(Selection{id:track.key().id().to_owned(),title:self.titles.get(track.key())?.0.clone(),duration_ms:track.duration_ms()})
    }
    pub(super) fn next_id(&self)->Option<String>{self.natural_next().map(|t|t.key().id().to_owned())}
    pub(super) fn has_next(&self)->bool{!self.player.upcoming(1).is_empty()||self.repeat==Repeat::All}
    pub(super) fn has_previous(&self)->bool{
        // All of this queue fits within MAX_UPCOMING, so the current
        // position follows from the count without duplicating queue state.
        self.player.current().is_some()&&(self.repeat==Repeat::All||self.player.queue_len()>self.player.upcoming(MAX_UPCOMING).len()+1)
    }
    pub(super) fn next(&mut self)->Option<Selection>{
        self.player.next_track().ok()?;self.current()
    }
    pub(super) fn previous(&mut self)->Option<Selection>{
        self.player.previous_track().ok()?;self.current()
    }
    pub(super) fn upcoming(&self)->impl Iterator<Item=&str>{
        let mut tracks:Vec<&Track>=if self.repeat==Repeat::One{self.player.current().into_iter().collect()}
            else{self.player.upcoming(5).iter().collect()};
        if tracks.is_empty()&&self.repeat==Repeat::All{tracks.extend(self.player.first_track());}
        tracks.into_iter().filter_map(|track|self.titles.get(track.key()).map(|v|v.0.as_str()))
    }
}
mod modes;
#[cfg(test)] mod tests;
