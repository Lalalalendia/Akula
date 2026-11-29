use super::{ExternalHistory,ExternalTotals};
use crate::{StoreError,valid_text};
use rusqlite::params;

impl ExternalHistory {
    /// Half-open UTC observation timestamp window [lo,hi). Credit is
    /// assigned wholly to the report time, not split across midnight.
    /// No inferred UTC interval or provider-specific play count.
    pub fn totals(&self,scope:&str,lo:i64,hi:i64)->Result<ExternalTotals,StoreError> {
        valid_text(scope,128)?;
        if lo<0 || hi<=lo {return Err(StoreError::InvalidInput);}
        Ok(self.conn.query_row(
            "WITH labels AS (
                SELECT SUM(o.estimated_ms) AS ms,COUNT(*) AS n
                FROM observation o JOIN observation_session s ON s.id=o.session_id
                WHERE s.scope=?1 AND o.observed_at_ms>=?2 AND o.observed_at_ms<?3
                GROUP BY o.source,o.title,o.artist,o.album
             ) SELECT COALESCE(SUM(ms),0),COALESCE(SUM(n),0),COUNT(*) FROM labels",
            params![scope,lo,hi],|r|Ok(ExternalTotals{
                estimated_ms:r.get(0)?,observations:r.get(1)?,distinct_labels:r.get(2)?
            }))?)
    }
}
