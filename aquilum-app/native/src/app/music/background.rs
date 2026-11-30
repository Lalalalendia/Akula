//! Explicit transfer of the single recording controller out of the dialog.
use super::{controller::Controller,history::Phase,model::Model};
use std::time::Instant;

#[derive(Clone,Copy,Debug,Eq,PartialEq)]
pub(super) enum RailState {Recording,Draining,Stopped}

pub(super) fn can_park(model:&Model)->bool {
    model.idle() && model.observing && model.history.phase==Phase::Recording
        && model.selected.as_ref().is_some_and(|s|s.approved)
}

#[derive(Default)]
pub(in super::super) struct Background(Option<Controller>);
impl Background {
    /// Transfer the exact selected session and history writer; never open a
    /// second session, restart a lost one or enable persistent observation.
    pub(super) fn park(&mut self,mut controller:Controller)->Result<(),Controller> {
        if self.0.is_some() || !can_park(&controller.model){return Err(controller);}
        controller.set_foreground_live(false,Instant::now());self.0=Some(controller);Ok(())
    }
    pub(super) fn take(&mut self)->Option<Controller> {self.0.take()}
    #[cfg(test)] pub(super) fn committed(&self)->Option<i64> {self.0.as_ref().map(|c|c.model.history.committed)}
    pub(super) fn state(&self)->Option<RailState> {
        self.0.as_ref().map(|c| {
            if c.model.observing {RailState::Recording}
            else if c.history_busy(){RailState::Draining}
            else {RailState::Stopped}
        })
    }
    pub(super) fn deadline(&self)->Option<Instant> {
        self.0.as_ref().and_then(Controller::deadline)
    }
    pub(super) fn poll(&mut self,now:Instant)->bool {
        let before=self.state();
        if let Some(c)=self.0.as_mut(){c.poll(now);}
        self.state()!=before
    }
    /// Stop collecting before app shutdown. A process exit is not a
    /// durable acknowledgment for any remaining in-flight SQLite receipt.
    pub(super) fn shutdown(&mut self,now:Instant) {
        if let Some(mut c)=self.take(){c.request_close(now);c.poll(now);}
    }
}
