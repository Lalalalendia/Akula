use super::super::reports::Period;
use super::{DeleteState,ExportState};
use akula_music_storage::external::report::history::{Field,HistoryPage,RowKey,groups::GroupPage};
use std::sync::Arc;

#[derive(Clone,Copy,Debug,Eq,PartialEq)]
pub(in super::super) enum Request {Open,Back,Search,Period(Period),Field(Field),Next,Previous,CancelExport,Grouped(bool),ArmDelete(RowKey),ConfirmDelete(u64),CancelDelete(u64)}

#[derive(Clone,Copy,Debug,Default,Eq,PartialEq)]
pub(in super::super) enum Phase {#[default] Unavailable,Closed,Loading,Ready,Failed,Closing}
#[derive(Clone,Debug,Eq,PartialEq)]
pub(in super::super) struct View {
    pub(in super::super) phase:Phase,
    pub(in super::super) period:Period,
    pub(in super::super) field:Field,
    pub(in super::super) draft:String,
    pub(in super::super) invalid:bool,
    pub(in super::super) dirty:bool,
    pub(in super::super) page:Option<Arc<HistoryPage>>,
    pub(in super::super) grouped:bool,
    pub(in super::super) groups:Option<Arc<GroupPage>>,
    pub(in super::super) previous:bool,
    pub(in super::super) export:ExportState,
    pub(in super::super) deletion:DeleteState,
}
impl View {
    pub(in super::super) fn active(&self)->bool { !matches!(self.phase,Phase::Unavailable|Phase::Closed) }
    pub(in super::super) fn editable(&self)->bool {!self.export.busy() && !self.deletion.locked() && matches!(self.phase,Phase::Ready|Phase::Failed)}
    pub(in super::super) fn navigable(&self)->bool {self.editable() && self.phase==Phase::Ready && !self.dirty && !self.invalid && self.has_page()}
}
