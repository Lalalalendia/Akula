use super::{Reports,Request};
use std::time::Instant;

impl Reports {
    pub(in super::super) fn action(&mut self,request:Request,now:Instant)->bool {
        match request {
            Request::Select(period) if self.view.report.is_some() && self.view.period!=period=>{
                self.view.period=period;true
            }
            Request::Rank(category) if self.view.report.is_some() && self.view.category!=category=>{
                self.view.category=category;true
            }
            Request::Activity(open) if self.view.report.as_ref().is_some_and(|r|r.report.exists)
                && self.view.activity_open!=open=>{
                self.view.activity_open=open;true
            }
            Request::Select(_)|Request::Rank(_)|Request::Activity(_)=>false,
            Request::Refresh=>self.refresh(now),
        }
    }
}
