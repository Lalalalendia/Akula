use super::{Browser,Phase,Request,View,ExportState,ReportReader};
use super::super::reports::Period;
use akula_music_storage::external::report::{history::{Field,HistoryRow,RowKey},worker::{HistoryReply,HistoryTask}};
use std::time::Instant;

#[derive(Clone,Copy,Debug,Default,Eq,PartialEq)]
pub(in super::super) enum DeleteState {
    #[default] Idle,Confirm{token:u64,key:RowKey},Running,Done(bool),Failed,
}
impl DeleteState {
    pub(in super::super) fn locked(self)->bool {matches!(self,Self::Confirm{..}|Self::Running)}
}
impl Default for View {
    fn default()->Self {Self{phase:Phase::Unavailable,period:Period::AllTime,field:Field::Any,
        draft:String::new(),invalid:false,dirty:false,page:None,groups:None,grouped:false,previous:false,export:ExportState::Idle,deletion:DeleteState::Idle}}
}

impl View {
    pub(in super::super) fn close_blocked(&self)->bool {self.export.busy() || self.deletion==DeleteState::Running}
    pub(in super::super) fn deletion_row(&self,key:RowKey)->Option<&HistoryRow> {
        self.page.as_ref()?.entries.iter().find(|r|r.key==key)
    }
}
impl Browser {
    pub(super) fn special_action(&mut self,request:Request,now:Instant)->Option<bool> {
        if request==Request::CancelExport {return Some(self.cancel_export());}
        match request {
            Request::ArmDelete(key)=>{
                if !self.view.navigable() || self.view.grouped || self.view.deletion_row(key).is_none(){return Some(false);}
                let Some(token)=self.delete_generation.checked_add(1) else{return Some(false);};
                self.delete_generation=token;
                self.view.deletion=DeleteState::Confirm{token,key};Some(true)
            }
            Request::CancelDelete(token)=>{
                if !matches!(self.view.deletion,DeleteState::Confirm{token:t,..} if t==token){return Some(false);}
                self.view.deletion=DeleteState::Idle;Some(true)
            }
            Request::ConfirmDelete(token)=>{
                let DeleteState::Confirm{token:t,key}=self.view.deletion else{return Some(false);};
                if t!=token || self.view.deletion_row(key).is_none(){return Some(false);}
                if self.reader.as_mut().is_none_or(|r|r.request(HistoryTask::Delete(key)).is_err()) {
                    self.view.deletion=DeleteState::Failed;
                }else{self.view.deletion=DeleteState::Running;self.due=Some(now);}
                Some(true)
            }
            _=>None,
        }
    }
    pub(super) fn poll_mutation(&mut self,now:Instant)->bool {
        if self.view.export.busy(){return self.poll_export(now);}
        let reply=self.reader.as_mut().map(ReportReader::poll);
        if matches!(reply,Some(Ok(None))){return self.later(now);}
        self.view.deletion=match reply {
            Some(Ok(Some(Ok(HistoryReply::Deleted(Ok(deleted))))))=>DeleteState::Done(deleted),
            _=>DeleteState::Failed,
        };
        // Invalidate all cached pages/cursors, including on uncertain failure.
        self.first(now);true
    }
}
