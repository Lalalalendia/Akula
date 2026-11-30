use super::{HistoryRow,PageRequest,RowKey};
use rusqlite::{Connection,Row,params,types::Type};

/// Refuse malformed metadata before copying it into the bounded page.
fn label(row:&Row<'_>,column:usize,required:bool)->rusqlite::Result<String> {
    let value=row.get_ref(column)?.as_str().map_err(|e|
        rusqlite::Error::FromSqlConversionFailure(column,Type::Text,Box::new(e)))?;
    if value.len()>2048 || value.contains('\0') || (required && value.trim().is_empty()) {
        return Err(rusqlite::Error::InvalidQuery);
    }
    Ok(value.to_owned())
}
pub(super) fn page(conn:&Connection,scope:&str,r:&PageRequest)->rusqlite::Result<Vec<HistoryRow>> {
    let f=&r.filter;
    let key=r.before;
    let mut statement=conn.prepare(include_str!("page.sql"))?;
    let rows=statement.query_map(params![scope,f.lo_ms,f.hi_ms,f.source.as_deref(),
        f.search.as_str(),f.field as i64,key.map(|k|k.observed_at_ms),
        key.map(|k|k.session_id),key.map(|k|k.seq),(r.limit+1) as i64],decode)?;
    rows.collect()
}

pub(super) fn decode(row:&Row<'_>)->rusqlite::Result<HistoryRow> {
    let key=RowKey{observed_at_ms:row.get(0)?,session_id:row.get(1)?,seq:row.get(2)?};
    let estimated_ms=row.get(3)?;
    if key.observed_at_ms<0 || key.session_id<=0 || key.seq<=0 ||
        !(1..=crate::external::MAX_ESTIMATED_MS).contains(&estimated_ms) {
        return Err(rusqlite::Error::InvalidQuery);
    }
    Ok(HistoryRow{key,estimated_ms,source:label(row,4,true)?,title:label(row,5,true)?,
        artist:label(row,6,false)?,album:label(row,7,false)?})
}
