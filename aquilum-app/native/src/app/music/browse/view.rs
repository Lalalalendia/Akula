use super::super::{model::{Model,Notice},reports::{Period,Phase as ReportPhase}};
use akula_music_storage::external::report::history::{Field,HistoryPage};
use std::sync::Arc;

#[derive(Clone,Copy,Debug,Eq,PartialEq)]
pub(in super::super) enum Request {Open,Back,Search,Period(Period),Field(Field),Next,Previous,CancelExport}

#[derive(Clone,Copy,Debug,Default,Eq,PartialEq)]
pub(in super::super) enum Phase {#[default] Unavailable,Closed,Loading,Ready,Failed,Closing}
#[derive(Clone,Copy,Debug,Default,Eq,PartialEq)]
pub(in super::super) enum ExportState {#[default] Idle,Running,Canceling,Done(u64),Failed,Canceled}
impl ExportState {
    pub(in super::super) fn busy(self)->bool {matches!(self,Self::Running|Self::Canceling)}
}
#[derive(Clone,Debug,Eq,PartialEq)]
pub(in super::super) struct View {
    pub(in super::super) phase:Phase,
    pub(in super::super) period:Period,
    pub(in super::super) field:Field,
    pub(in super::super) draft:String,
    pub(in super::super) invalid:bool,
    pub(in super::super) dirty:bool,
    pub(in super::super) page:Option<Arc<HistoryPage>>,
    pub(in super::super) previous:bool,
    pub(in super::super) export:ExportState,
}
impl Default for View {
    fn default()->Self {Self{phase:Phase::Unavailable,period:Period::AllTime,field:Field::Any,
        draft:String::new(),invalid:false,dirty:false,page:None,previous:false,export:ExportState::Idle}}
}
impl View {
    pub(in super::super) fn active(&self)->bool { !matches!(self.phase,Phase::Unavailable|Phase::Closed) }
    pub(in super::super) fn editable(&self)->bool {!self.export.busy() && matches!(self.phase,Phase::Ready|Phase::Failed)}
    pub(in super::super) fn navigable(&self)->bool {self.editable() && self.phase==Phase::Ready && !self.dirty && !self.invalid && self.page.is_some()}
}
pub(in super::super) fn can_open(model:&Model)->bool {
    model.browser.phase==Phase::Closed && !model.maintenance.locked() &&
        !model.observing && !model.history.busy() && model.pending.is_none() &&
        model.notice!=Notice::Opening && model.report.phase!=ReportPhase::Loading
}
