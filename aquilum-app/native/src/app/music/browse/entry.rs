use super::{Browser,Phase,View,Dashboard,ReportReader};
use std::time::Instant;

impl Browser {
    pub(in super::super) fn open(&mut self,retired:Option<ReportReader<Dashboard>>,now:Instant)->bool {
        if self.view.phase!=Phase::Closed || self.directory.is_none(){return false;}
        self.retired=retired;
        self.view=View{phase:Phase::Ready,..View::default()};
        self.first(now);true
    }
}
