use super::{Bounds,PeriodTotals,ExternalTotals};
use rusqlite::{Connection,Row,params};

fn window(row:&Row<'_>,at:usize)->rusqlite::Result<ExternalTotals> {
    Ok(ExternalTotals{estimated_ms:row.get(at)?,observations:row.get(at+1)?,distinct_labels:row.get(at+2)?})
}

/// One scan/group by metadata, not four separate connections or snapshots.
pub(super) fn totals(conn:&Connection,scope:&str,b:Bounds)->rusqlite::Result<PeriodTotals> {
    conn.query_row(include_str!("periods.sql"),
        params![scope,b.end_ms,b.day_start_ms,b.week_start_ms,b.month_start_ms],
        |r|Ok(PeriodTotals{day:window(r,0)?,week:window(r,3)?,
            month:window(r,6)?,all_time:window(r,9)?}))
}
