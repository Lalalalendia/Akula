//! Read-only pages of committed external-player observation receipts.
mod query; pub mod export; pub mod groups;

use super::{ReportError,snapshot};
use crate::{StoreError,valid_text};
use std::path::Path;

pub const MAX_PAGE:usize=100;
pub const MAX_SEARCH_BYTES:usize=256;

#[derive(Clone,Copy,Debug,Default,Eq,PartialEq)]
pub enum Field {#[default] Any=0,Track=1,Artist=2,Album=3}
#[derive(Clone,Debug,Eq,PartialEq)]
pub struct Filter {
    pub lo_ms:i64,
    pub hi_ms:i64,
    /// Optional exact source label.
    pub source:Option<String>,
    pub field:Field,
    /// Literal substring, ASCII case-insensitive; non-ASCII case-sensitive.
    pub search:String,
}
impl Filter {
    fn validate(&self)->Result<(),ReportError> {
        if self.lo_ms<0 || self.hi_ms<=self.lo_ms ||
            self.search.len()>MAX_SEARCH_BYTES || self.search.contains('\0') {
            return Err(StoreError::InvalidInput.into());
        }
        if let Some(source)=&self.source {valid_text(source,2048)?;}
        Ok(())
    }
}

#[derive(Clone,Copy,Debug,Eq,Ord,PartialEq,PartialOrd)]
pub struct RowKey {
    pub observed_at_ms:i64,
    pub session_id:i64,
    pub seq:i64,
}
#[derive(Clone,Debug,Eq,PartialEq)]
pub struct HistoryRow {
    pub key:RowKey,
    pub estimated_ms:i64,
    pub source:String,
    pub title:String,
    pub artist:String,
    pub album:String,
}

/// A continuation carries the exact filter and exclusive sort key. A new
/// filter or refresh starts again at the first page. No OFFSET scans.
#[derive(Clone,Debug,Eq,PartialEq)]
pub struct PageRequest {
    filter:Filter,
    limit:usize,
    before:Option<RowKey>,
}
impl PageRequest {
    pub fn first(filter:Filter,limit:usize)->Result<Self,ReportError> {
        filter.validate()?;
        if !(1..=MAX_PAGE).contains(&limit){return Err(StoreError::InvalidInput.into());}
        Ok(Self{filter,limit,before:None})
    }
    pub fn filter(&self)->&Filter {&self.filter}
    pub fn limit(&self)->usize {self.limit}
}

#[derive(Clone,Debug,Eq,PartialEq)]
pub struct HistoryPage {
    pub exists:bool,
    pub entries:Vec<HistoryRow>,
    next:Option<PageRequest>,
}
impl HistoryPage {
    pub fn next_request(&self)->Option<PageRequest> {self.next.clone()}
}

/// Each page is its own committed read snapshot, not a held transaction
/// spanning user interaction. Strict descending keys prevent duplicates
/// within a forward traversal, but concurrent backdated inserts can
/// appear and deletes can remove upcoming rows. Refresh for a new view.
/// The host must discard continuations and cached pages after clearing.
pub fn read_history(directory:&Path,scope:&str,request:PageRequest)->Result<HistoryPage,ReportError> {
    valid_text(scope,128)?;
    let result=snapshot::read(directory,|conn|Ok(query::page(conn,scope,&request)?))?;
    let exists=result.is_some();
    let mut entries=result.unwrap_or_default();
    let more=entries.len()>request.limit;
    entries.truncate(request.limit);
    let next=if more {entries.last().map(|r|PageRequest{before:Some(r.key),..request})}else{None};
    Ok(HistoryPage{exists,entries,next})
}
