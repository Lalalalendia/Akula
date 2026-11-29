use rusqlite::{Error, Row, Result};

/// SQLite INTEGER is signed. Never reinterpret negative rows as huge counts.
pub(super) fn nonnegative(row: &Row<'_>, index: usize) -> Result<u64> {
    let value: i64 = row.get(index)?;
    u64::try_from(value).map_err(|_| Error::IntegralValueOutOfRange(index,value))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn checked_signed_integer_conversion() {
        let conn=rusqlite::Connection::open_in_memory().unwrap();
        for n in [0i64,1,i64::MAX] {
            assert_eq!(conn.query_row("SELECT ?1",[n],|r| nonnegative(r,0)).unwrap(),n as u64);
        }
        assert!(matches!(conn.query_row("SELECT -1",[],|r| nonnegative(r,0)),
            Err(Error::IntegralValueOutOfRange(0,-1))));
    }
}
