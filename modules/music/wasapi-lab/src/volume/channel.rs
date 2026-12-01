//! Lazily open Core Audio on the already admitted helper owner thread.
use super::Probe;
use akula_music::volume::channel::{Action,Answer};

#[derive(Default)]
pub(crate) struct Mixer {
    probe:Option<Probe>,
    listing:Option<u64>,
    selection:Option<u64>,
}
impl Mixer {
    pub(crate) fn action(&mut self,action:Action)->Answer {
        if action==Action::Clear {
            *self=Self::default();return Answer::Cleared;
        }
        let answer=self.execute(action).unwrap_or(Answer::Unavailable);
        if matches!(answer,Answer::Unavailable){*self=Self::default();}
        answer
    }
    fn execute(&mut self,action:Action)->Option<Answer>{
        if action==Action::List {
            self.selection=None;self.listing=None;
            if self.probe.is_none(){self.probe=Some(Probe::open().ok()?);}
        }
        let probe=self.probe.as_mut()?;
        Some(match action {
            Action::List=>{
                let (revision,rows)=probe.list().ok()?;
                self.listing=Some(revision);
                Answer::Listed(rows)
            }
            Action::Select(index)=>{
                self.selection=None;
                let (revision,status)=probe.select(self.listing?,usize::from(index)).ok()?;
                self.selection=Some(revision);
                Answer::Selected(status)
            }
            Action::Confirm=>Answer::Confirmed(probe.confirm(self.selection?).ok()?),
            Action::Status=>Answer::Status(probe.status(self.selection?).ok()?),
            Action::Set(request)=>Answer::Applied(probe.request(self.selection?,request).ok()?),
            Action::Clear=>return None,
        })
    }
}
