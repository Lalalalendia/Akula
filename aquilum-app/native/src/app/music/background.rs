//! One controller is transferred out of the dialog, either for explicit
//! recording or a visible mini-player. Neither mode creates another helper.
use super::{controller::Controller,history::Phase,model::{Intent,Model},mini};
use masonry::core::{ErasedAction,NewWidget,Widget,WidgetId};
use std::time::Instant;

#[derive(Clone,Copy,Debug,Eq,PartialEq)]
pub(super) enum RailState {Recording,Draining,Stopped}

pub(super) fn can_park(model:&Model)->bool {
    model.idle() && model.observing && model.history.phase==Phase::Recording
        && model.selected.as_ref().is_some_and(|s|s.approved)
}

pub(super) fn can_mini(model:&Model)->bool {
    model.idle() && !model.observing && !model.history.busy()
        && !model.maintenance.locked() && !model.browser.active()
        && model.selected.as_ref().is_some_and(|s|s.approved)
}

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
    pub(super) fn park_mini(&mut self,mut controller:Controller,now:Instant)->Result<(),Controller> {
        if self.controller.is_some() || !can_mini(&controller.model) || controller.history_busy(){return Err(controller);}
        controller.set_foreground_live(true,now);self.mini=true;self.controller=Some(controller);Ok(())
    }
    pub(super) fn take(&mut self)->Option<Controller> {
        self.mini=false;self.ids=None;self.controller.take()
    }
    pub(super) fn has_mini(&self)->bool {self.mini}
    #[cfg(test)] pub(super) fn committed(&self)->Option<i64> {self.controller.as_ref().map(|c|c.model.history.committed)}
    pub(super) fn state(&self)->Option<RailState> {
        if self.mini{return None;}
        self.controller.as_ref().map(|c| {
            if c.model.observing {RailState::Recording}
            else if c.history_busy(){RailState::Draining}
            else {RailState::Stopped}
        })
    }
    pub(super) fn deadline(&self)->Option<Instant> {
        self.controller.as_ref().and_then(Controller::deadline)
    }
    pub(super) fn poll(&mut self,now:Instant)->bool {
        let before=self.state();
        let changed=self.controller.as_mut().is_some_and(|c|c.poll(now));
        (self.mini && changed) || self.state()!=before
    }
    pub(super) fn mini_widget(&mut self)->Option<NewWidget<dyn Widget>> {
        self.ids=None;
        if !self.mini{return None;}
        let (widget,ids)=mini::view(&self.controller.as_ref()?.model);
        self.ids=Some(ids);Some(widget.erased())
    }
    pub(super) fn mini_action(&self,id:WidgetId,action:&ErasedAction)->Option<mini::Action> {
        if !self.mini{return None;}
        self.ids.as_ref()?.resolve(id,action)
    }
    pub(super) fn mini_control(&mut self,intent:Intent,now:Instant)->bool {
        self.mini && matches!(intent,Intent::Control(..))
            && self.controller.as_mut().is_some_and(|c|c.action(intent,now))
    }
    pub(super) fn dismiss_mini(&mut self,now:Instant) {
        if self.mini {self.shutdown(now);}
    }
    /// Stop collecting before app shutdown. A process exit is not a
    /// durable acknowledgment for any remaining in-flight SQLite receipt.
    pub(super) fn shutdown(&mut self,now:Instant) {
        if let Some(mut c)=self.take(){c.request_close(now);c.poll(now);}
    }
}
