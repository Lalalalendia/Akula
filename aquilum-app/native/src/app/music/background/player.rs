use super::{Background,Controller,can_park}; mod close;
use super::super::{model::{Intent,Model,Section},mini};
use masonry::core::{ErasedAction,NewWidget,Widget,WidgetId};
use std::time::Instant;

pub(in super::super) fn can_mini(model:&Model)->bool {
    model.idle() && ((!model.observing && !model.history.busy()) || can_park(model))
        && !model.maintenance.locked() && !model.browser.active()
        && model.selected.as_ref().is_some_and(|s|s.approved)
}

impl Background {
    pub(in super::super) fn park_mini(&mut self,mut controller:Controller,now:Instant)->Result<(),Controller> {
        if self.controller.is_some() || !can_mini(&controller.model) || (controller.history_busy() && !can_park(&controller.model)){return Err(controller);}
        controller.model.section=Section::Player;controller.set_foreground_live(true,now);self.mini=true;self.controller=Some(controller);Ok(())
    }
    pub(in super::super) fn mini_widget(&mut self)->Option<NewWidget<dyn Widget>> {
        self.ids=None;
        if !self.mini{return None;}
        let (widget,ids)=mini::view(&self.controller.as_ref()?.model);
        self.ids=Some(ids);Some(widget.erased())
    }
    pub(in super::super) fn mini_action(&self,id:WidgetId,action:&ErasedAction)->Option<mini::Action> {
        if !self.mini{return None;}
        self.ids.as_ref()?.resolve(id,action)
    }
    pub(in super::super) fn mini_control(&mut self,intent:Intent,now:Instant)->bool {
        self.mini && matches!(intent,Intent::Control(..)|Intent::Observe(_,false)|Intent::Mixer(akula_music::volume::channel::Command::Set{..}|akula_music::volume::channel::Command::Status{..}))
            && self.controller.as_mut().is_some_and(|c|c.action(intent,now))
    }
}
