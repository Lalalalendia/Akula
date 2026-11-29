use super::{RankedLabel,RankedList,RankingRequest};
use rusqlite::{Connection,params};

#[derive(Clone,Copy)]
pub(super) enum Kind {Track=0,Artist=1,Album=2}

pub(super) fn rank(conn:&Connection,scope:&str,r:RankingRequest,kind:Kind)->rusqlite::Result<RankedList> {
    let mut statement=conn.prepare(include_str!("rank.sql"))?;
    let rows=statement.query_map(params![scope,r.lo_ms,r.hi_ms,kind as i64,(r.limit+1) as i64],|row|Ok(RankedLabel{
        source:row.get(0)?,title:row.get(1)?,artist:row.get(2)?,album:row.get(3)?,
        estimated_ms:row.get(4)?,observations:row.get(5)?,
    }))?;
    let mut entries=rows.collect::<rusqlite::Result<Vec<_>>>()?;
    let truncated=entries.len()>r.limit;
    entries.truncate(r.limit);
    Ok(RankedList{entries,truncated})
}
