use super::{Controller,Intent};
use super::super::browse::{Request,can_open};
use std::time::Instant;

impl Controller {
    pub(in super::super) fn edit_history_search(&mut self,text:&str)->bool {
        let changed=self.browser.edit(text);
        if changed{self.model.browser=self.browser.view();}
        changed
    }
    pub(super) fn browse_action(&mut self,intent:Intent,now:Instant)->Option<bool> {
        if let Intent::Browse(request)=intent {
            if self.model.maintenance.locked(){return Some(false);}
            let changed=if request==Request::Open {
                if !can_open(&self.model) || self.schedule.is_some(){return Some(false);}
                self.browser.open(self.reports.take_reader(),now)
            }else{self.browser.action(request,now)};
            self.model.browser=self.browser.view();if changed {self.invalidate_deleted_history();}return Some(changed);
        }
        self.model.browser.active().then_some(false)
    }
}
