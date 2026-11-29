use super::{RankedList,RankingRequest,periods};

#[derive(Clone,Copy)]
pub(super) enum Kind {Track=0,Artist=1,Album=2}

pub(super) fn rank(conn:&rusqlite::Connection,scope:&str,r:RankingRequest,kind:Kind)->rusqlite::Result<RankedList> {
    let mut ranked=periods::rank_windows(conn,scope,r.lo_ms,r.hi_ms,r.limit,kind,[None;3])?;
    Ok(std::mem::take(&mut ranked[3]))
}
