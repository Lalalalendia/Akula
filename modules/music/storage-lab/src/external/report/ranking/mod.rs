//! Top estimated playback labels, never provider identities or play counts.
mod query; mod periods; pub(super) use periods::dashboard_rankings;

use super::{ReportError,snapshot};
use crate::{StoreError,valid_text};
use std::path::Path;

pub const MAX_RANK:usize=50;
#[derive(Clone,Copy,Debug,Eq,PartialEq)]
pub struct RankingRequest {
    pub lo_ms:i64,
    pub hi_ms:i64,
    pub limit:usize,
}
impl RankingRequest {
    fn validate(self)->Result<(),ReportError> {
        if self.lo_ms<0 || self.hi_ms<=self.lo_ms || !(1..=MAX_RANK).contains(&self.limit) {
            return Err(StoreError::InvalidInput.into());
        }
        Ok(())
    }
}

/// Exact reported labels, scoped by source. Track identity also includes
/// artist and album; album identity includes artist. Artist/album lists
/// exclude missing or ASCII-whitespace-only names. No name normalization.
#[derive(Clone,Debug,Eq,PartialEq)]
pub struct RankedLabel {
    pub source:String,
    pub title:String,
    pub artist:String,
    pub album:String,
    pub estimated_ms:i64,
    /// Number of contributing receipts; NOT number of plays.
    pub observations:i64,
}
#[derive(Clone,Debug,Default,Eq,PartialEq)]
pub struct RankedList {
    pub entries:Vec<RankedLabel>,
    pub truncated:bool,
}
#[derive(Clone,Debug,Default,Eq,PartialEq)]
pub struct Rankings {
    pub tracks:RankedList,
    pub artists:RankedList,
    pub albums:RankedList,
}
#[derive(Clone,Debug,Eq,PartialEq)]
pub struct RankingReport {
    pub request:RankingRequest,
    pub exists:bool,
    pub rankings:Rankings,
}

/// Three rankings from one committed read transaction. Use on a background
/// worker. At most 50 returned labels per list; stable duration-first order.
/// Results are not necessarily from the same snapshot as a separate totals
/// request, even if its cutoff is identical.
pub fn read_rankings(directory:&Path,scope:&str,request:RankingRequest)->Result<RankingReport,ReportError> {
    valid_text(scope,128)?;
    request.validate()?;
    let result=snapshot::read(directory,|conn|Ok(Rankings{
        tracks:query::rank(conn,scope,request,query::Kind::Track)?,
        artists:query::rank(conn,scope,request,query::Kind::Artist)?,
        albums:query::rank(conn,scope,request,query::Kind::Album)?,
    }))?;
    Ok(RankingReport{request,exists:result.is_some(),rankings:result.unwrap_or_default()})
}
