//! One controller is transferred out of the dialog, either for explicit
//! recording or a visible mini-player. Neither mode creates another helper.
use super::{controller::Controller,mini};
use std::time::Instant;

mod player; mod pulse;
mod rail;
pub(super) use player::can_mini;
pub(super) use rail::{can_park,RailState};

#[derive(Default)]
pub(in super::super) struct Background {
    controller:Option<Controller>,
    mini:bool,
    ids:Option<mini::Ids>,
}
impl Background {
    pub(super) fn park(&mut self,mut controller:Controller)->Result<(),Controller> {
        if self.controller.is_some() || !can_park(&controller.model){return Err(controller);}
        controller.set_foreground_live(false,Instant::now());self.controller=Some(controller);Ok(())
    }
    pub(super) fn take(&mut self)->Option<Controller> {
        self.mini=false;self.ids=None;self.controller.take()
    }
    pub(super) fn has_mini(&self)->bool {self.mini}
    #[cfg(test)] pub(super) fn committed(&self)->Option<i64> {self.controller.as_ref().map(|c|c.model.history.committed)}
    pub(super) fn deadline(&self)->Option<Instant> {
        self.controller.as_ref().and_then(Controller::deadline)
    }
    pub(super) fn poll(&mut self,now:Instant)->bool {
        let before=self.state();
        let changed=self.controller.as_mut().is_some_and(|c|c.poll(now));
        (self.mini && changed) || self.state()!=before
    }
    /// Stop collecting before app shutdown. A process exit is not a
    /// durable acknowledgment for any remaining in-flight SQLite receipt.
    pub(super) fn shutdown(&mut self,now:Instant) {
        if let Some(mut c)=self.take(){c.request_close(now);c.poll(now);}
    }
}
