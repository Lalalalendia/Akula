use super::{Browser,Phase,View};
use akula_music_storage::external::report::{ReportError,history::{Filter,PageRequest,groups::GroupRequest},worker::{HistoryReply,HistoryTask}};
use std::sync::Arc;

#[derive(Clone)]
pub(super) enum Query {Raw(PageRequest),Grouped(GroupRequest)}
impl Query {
    pub(super) fn first(filter:Filter,limit:usize,grouped:bool)->Result<Self,ReportError> {
        if grouped {GroupRequest::first(filter,limit).map(Self::Grouped)}
        else {PageRequest::first(filter,limit).map(Self::Raw)}
    }
    pub(super) fn filter(&self)->&Filter {
        match self {Self::Raw(r)=>r.filter(),Self::Grouped(r)=>r.filter()}
    }
    pub(super) fn into_task(self)->HistoryTask {
        match self {Self::Raw(r)=>HistoryTask::Page(r),Self::Grouped(r)=>HistoryTask::Groups(r)}
    }
}
impl View {
    pub(super) fn clear_pages(&mut self) {self.page=None;self.groups=None;}
    pub(super) fn has_page(&self)->bool {
        if self.grouped {self.groups.is_some()}else{self.page.is_some()}
    }
    pub(super) fn next_query(&self)->Option<Query> {
        if self.grouped {self.groups.as_ref()?.next_request().map(Query::Grouped)}
        else {self.page.as_ref()?.next_request().map(Query::Raw)}
    }
}
impl Browser {
    pub(super) fn accept_page(&mut self,reply:HistoryReply)->bool {
        self.view.clear_pages();
        match reply {
            HistoryReply::Page(page) if !self.view.grouped=>self.view.page=Some(Arc::new(page)),
            HistoryReply::Groups(page) if self.view.grouped=>self.view.groups=Some(Arc::new(page)),
            _=>return self.failed(),
        }
        self.view.phase=Phase::Ready;
        self.view.previous=!self.previous.is_empty();self.due=None;true
    }
}
