use super::super::{HistoryRow,RowKey};
use rusqlite::{Row,types::Type};

/// Refuse malformed metadata before copying it into the bounded page.
fn label(row:&Row<'_>,column:usize,required:bool)->rusqlite::Result<String> {
    let value=row.get_ref(column)?.as_str().map_err(|e|
        rusqlite::Error::FromSqlConversionFailure(column,Type::Text,Box::new(e)))?;
    if value.len()>2048 || value.contains('\0') || (required && value.trim().is_empty()) {
        return Err(rusqlite::Error::InvalidQuery);
    }
    Ok(value.to_owned())
}
pub(in super::super) fn decode(row:&Row<'_>)->rusqlite::Result<HistoryRow> {
    let key=RowKey{observed_at_ms:row.get(0)?,session_id:row.get(1)?,seq:row.get(2)?};
    let estimated_ms=row.get(3)?;
    if key.observed_at_ms<0 || key.session_id<=0 || key.seq<=0 ||
        !(1..=crate::external::MAX_ESTIMATED_MS).contains(&estimated_ms) {
        return Err(rusqlite::Error::InvalidQuery);
    }
    Ok(HistoryRow{key,estimated_ms,source:label(row,4,true)?,title:label(row,5,true)?,
        artist:label(row,6,false)?,album:label(row,7,false)?})
}
