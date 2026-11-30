use super::{HistoryRow,PageRequest};
use rusqlite::{Connection,params};
mod decode; pub(super) use decode::decode;

pub(super) fn page(conn:&Connection,scope:&str,r:&PageRequest)->rusqlite::Result<Vec<HistoryRow>> {
    let f=&r.filter;
    let key=r.before;
    let mut statement=conn.prepare(include_str!("page.sql"))?;
    let rows=statement.query_map(params![scope,f.lo_ms,f.hi_ms,f.source.as_deref(),
        f.search.as_str(),f.field as i64,key.map(|k|k.observed_at_ms),
        key.map(|k|k.session_id),key.map(|k|k.seq),(r.limit+1) as i64],decode)?;
    rows.collect()
}
