use super::{Browser,Phase,View};
use super::super::{model::{Model,Notice},reports::Phase as ReportPhase};

impl Browser {
    pub(super) fn failed(&mut self)->bool {
        self.reader=None;self.pending=None;self.view.clear_pages();
        self.view.phase=Phase::Failed;self.due=None;true
    }
    pub(in super::super) fn close(&mut self) {
        self.cancel_export();self.export_cancel=None;
        self.reader=None;self.retired=None;self.pending=None;self.current=None;
        self.previous.clear();self.due=None;
        self.view=View{phase:if self.directory.is_some(){Phase::Closed}else{Phase::Unavailable},..View::default()};
    }
}

impl Drop for Browser {
    fn drop(&mut self) {self.cancel_export();}
}

pub(in super::super) fn can_open(model:&Model)->bool {
    model.browser.phase==Phase::Closed && !model.maintenance.locked() &&
        !model.observing && !model.history.busy() && model.pending.is_none() &&
        model.notice!=Notice::Opening && model.report.phase!=ReportPhase::Loading
}
