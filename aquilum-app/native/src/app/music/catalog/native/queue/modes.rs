//! Preserve the current audio and visited prefix when a queue mode changes.
use super::{Queue,Selection,Repeat,Track,MAX_UPCOMING};

impl Queue {
    pub(in super::super) fn repeat(&self)->Repeat{self.repeat}
    pub(in super::super) fn shuffled(&self)->bool{self.shuffled}
    pub(in super::super) fn cycle_repeat(&mut self){
        self.set_repeat(match self.repeat{Repeat::Off=>Repeat::One,Repeat::One=>Repeat::All,Repeat::All=>Repeat::Off});
    }
    fn set_repeat(&mut self,repeat:Repeat){self.repeat=repeat;self.player.set_repeat(repeat);}
    pub(in super::super) fn toggle_shuffle(&mut self){
        let enabled=!self.shuffled;
        self.set_shuffle(enabled,||uuid::Uuid::new_v4().as_u128());
    }
    fn set_shuffle(&mut self,enabled:bool,mut random:impl FnMut()->u128){
        if enabled==self.shuffled{return;}
        let tail=self.player.upcoming(MAX_UPCOMING);
        let mut order:Vec<usize>=(0..tail.len()).collect();
        if enabled{
            // A random key is generated once per entry. Sorting those keys
            // yields a permutation without adding another RNG dependency.
            order.sort_by_cached_key(|_|random());
        }else{
            order.sort_by_key(|i|self.titles[tail[*i].key()].1);
        }
        if self.player.reorder_upcoming(&order).is_ok(){self.shuffled=enabled;}
    }
    pub(super) fn natural_next(&self)->Option<&Track>{
        if self.repeat==Repeat::One{return self.player.current();}
        self.player.upcoming(1).first().or_else(||{
            if self.repeat==Repeat::All{self.player.first_track()}else{None}
        })
    }
    pub(in super::super) fn natural_end(&mut self)->Option<Selection>{
        if self.repeat==Repeat::One{self.current()}else{self.next()}
    }
    pub(in super::super) fn preview_available(&self)->bool{self.natural_next().is_some()}
}

#[cfg(test)] mod tests;
