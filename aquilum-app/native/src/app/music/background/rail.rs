use super::Background;
use super::super::{history::Phase,model::Model};

#[derive(Clone,Copy,Debug,Eq,PartialEq)]
pub(in super::super) enum RailState {Recording,Draining,Stopped}

pub(in super::super) fn can_park(model:&Model)->bool {
    model.idle() && model.observing && model.history.phase==Phase::Recording
        && model.selected.as_ref().is_some_and(|s|s.approved)
}

impl Background {
    pub(in super::super) fn state(&self)->Option<RailState> {
        self.controller.as_ref().and_then(|c| {
            if c.model.observing {Some(RailState::Recording)}
            else if c.history_busy(){Some(RailState::Draining)}
            else if self.mini {None}else{Some(RailState::Stopped)}
        })
    }
}
