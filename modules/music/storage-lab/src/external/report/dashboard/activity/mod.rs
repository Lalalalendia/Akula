//! Approximate receipt activity, not full plays or confirmed audible time.
use super::super::Bounds;
use rusqlite::{Connection,Row,params};

pub const DAY_MS:i64=86_400_000;
pub const RECENT_DAYS:usize=30;

#[derive(Clone,Copy,Debug,Default,Eq,PartialEq)]
pub struct PeriodActivity {
    /// Distinct durable observation sessions contributing to this window.
    pub sessions:i64,
    pub sources:i64,
    /// UTC calendar dates containing at least one credited receipt.
    pub active_utc_days:i64,
    pub first_ms:Option<i64>,
    pub last_ms:Option<i64>,
}
#[derive(Clone,Copy,Debug,Default,Eq,PartialEq)]
pub struct DailyActivity {
    pub utc_start_ms:i64,
    pub estimated_ms:i64,
    pub observations:i64,
}
#[derive(Clone,Debug,Default,Eq,PartialEq)]
pub struct Activity {
    /// Same independent local period cutoffs as Dashboard::report.
    pub periods:[PeriodActivity;4],
    /// Latest UTC date (possibly partial) and up to 29 preceding dates,
    /// oldest first, with empty dates retained. Bounded even for old history.
    pub recent_utc:Vec<DailyActivity>,
}

pub(super) fn empty(b:Bounds)->Activity {
    let last=(b.end_ms-1)/DAY_MS;
    let first=(last-(RECENT_DAYS as i64-1)).max(0);
    Activity{periods:Default::default(),recent_utc:(first..=last)
        .map(|day|DailyActivity{utc_start_ms:day*DAY_MS,..Default::default()}).collect()}
}
fn period(r:&Row<'_>,at:usize)->rusqlite::Result<PeriodActivity> {
    Ok(PeriodActivity{sessions:r.get(at)?,sources:r.get(at+1)?,active_utc_days:r.get(at+2)?,
        first_ms:r.get(at+3)?,last_ms:r.get(at+4)?})
}
pub(super) fn read(conn:&Connection,scope:&str,b:Bounds)->rusqlite::Result<Activity> {
    let mut activity=empty(b);
    activity.periods=conn.query_row(include_str!("periods.sql"),
        params![scope,b.end_ms,b.day_start_ms,b.week_start_ms,b.month_start_ms],
        |r|Ok([period(r,0)?,period(r,5)?,period(r,10)?,period(r,15)?]))?;
    let start=activity.recent_utc.first().ok_or(rusqlite::Error::InvalidQuery)?.utc_start_ms;
    let mut stmt=conn.prepare(include_str!("daily.sql"))?;
    let rows=stmt.query_map(params![scope,start,b.end_ms],|r|Ok((
        r.get::<_,i64>(0)?,r.get::<_,i64>(1)?,r.get::<_,i64>(2)?)))?;
    for row in rows {
        let (day,ms,n)=row?;
        let i=usize::try_from(day-start/DAY_MS).map_err(|_|rusqlite::Error::InvalidQuery)?;
        let bucket=activity.recent_utc.get_mut(i).ok_or(rusqlite::Error::InvalidQuery)?;
        bucket.estimated_ms=ms;bucket.observations=n;
    }
    Ok(activity)
}
