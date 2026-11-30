//! Approximate contiguous groups of saved external progress receipts.
//! A group is NOT a verified complete play or provider-unique track.
use super::{Filter,HistoryRow,MAX_PAGE,ReportError,RowKey,query,snapshot};
use crate::{StoreError,valid_text};
use rusqlite::{Connection,params};
use std::{collections::BTreeMap,path::Path};

mod fold;
use fold::GroupFold;

/// Conservative upper bound derived from the observer's eight-second
/// maximum accepted sampling span. Larger gaps break an inferred group.
pub const MAX_GROUP_GAP_MS:i64=8000;

#[derive(Clone,Debug,Eq,PartialEq)]
pub struct ListeningGroup {
    pub first:RowKey,
    pub last:RowKey,
    pub estimated_ms:i64,
    pub observations:u64,
    pub source:String,
    pub title:String,
    pub artist:String,
    pub album:String,
}
#[derive(Clone,Debug,Eq,PartialEq)]
pub struct GroupRequest {
    filter:Filter,
    limit:usize,
    before:Option<RowKey>,
}
impl GroupRequest {
    pub fn first(filter:Filter,limit:usize)->Result<Self,ReportError> {
        filter.validate()?;
        if !(1..=MAX_PAGE).contains(&limit){return Err(StoreError::InvalidInput.into());}
        Ok(Self{filter,limit,before:None})
    }
    pub fn filter(&self)->&Filter {&self.filter}
    pub fn limit(&self)->usize {self.limit}
}
#[derive(Clone,Debug,Eq,PartialEq)]
pub struct GroupPage {
    pub exists:bool,
    pub entries:Vec<ListeningGroup>,
    next:Option<GroupRequest>,
}
impl GroupPage {
    pub fn next_request(&self)->Option<GroupRequest> {self.next.clone()}
}

/// One committed read snapshot per page. Fold in session/sequence order
/// (not global timestamp order) so interleaved sessions cannot merge or
/// split each other's groups. The period clips receipts, not whole plays.
/// Group continuations apply AFTER folding, so a group is never cut by
/// a page boundary. Keep only the newest limit+1 completed groups and
/// one in-progress group in Rust; each page scans the matching receipts.
/// Concurrent mutation can change later pages: refresh after any change.
pub fn read_groups(directory:&Path,scope:&str,request:GroupRequest)->Result<GroupPage,ReportError> {
    valid_text(scope,128)?;
    let result=snapshot::read(directory,|conn|collect(conn,scope,&request))?;
    let exists=result.is_some();
    let mut entries=result.unwrap_or_default();
    let more=entries.len()>request.limit;
    entries.truncate(request.limit);
    let next=if more {entries.last().map(|g|GroupRequest{before:Some(g.last),..request})}else{None};
    Ok(GroupPage{exists,entries,next})
}
fn collect(conn:&Connection,scope:&str,r:&GroupRequest)->Result<Vec<ListeningGroup>,ReportError> {
    let f=&r.filter;
    let mut statement=conn.prepare(include_str!("rows.sql"))?;
    let mut rows=statement.query(params![scope,f.lo_ms,f.hi_ms,f.source.as_deref(),f.search.as_str(),f.field as i64])?;
    let mut top=BTreeMap::<RowKey,ListeningGroup>::new();
    let mut retain=|group:ListeningGroup| {
        if r.before.is_none_or(|key|group.last<key) {
            top.insert(group.last,group);
            if top.len()>r.limit+1 {top.pop_first();}
        }
    };
    let mut fold=GroupFold::default();
    while let Some(row)=rows.next()? {
        if let Some(done)=fold.push(query::decode(row)?)? {retain(done);}
    }
    if let Some(done)=fold.finish(){retain(done);}
    Ok(top.into_values().rev().collect())
}
