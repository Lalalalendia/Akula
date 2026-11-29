//! Resolve local calendar starts, including midnight gaps and folds.
use akula_music_storage::external::report::Bounds;
use chrono::{DateTime,Datelike,Days,NaiveDate,NaiveDateTime,TimeDelta,TimeZone};

/// The earliest representable second at or after local midnight. Ordinary
/// midnight takes one lookup. A skipped civil date or midnight gap searches
/// at most 48 hours, then checks the final minute at second resolution.
pub(in super::super) fn first_valid(date:NaiveDate,mut resolve:impl FnMut(NaiveDateTime)->Option<i64>)->Option<i64> {
    let midnight=date.and_hms_opt(0,0,0)?;
    if let Some(t)=resolve(midnight){return Some(t);}
    for minute in 1..=2880 {
        let local=midnight.checked_add_signed(TimeDelta::minutes(minute))?;
        if let Some(t)=resolve(local) {
            for seconds in 1..60 {
                let candidate=local.checked_sub_signed(TimeDelta::seconds(60-seconds))?;
                if let Some(earlier)=resolve(candidate){return Some(earlier);}
            }
            return Some(t);
        }
    }
    None
}

pub(in super::super) fn bounds_at<Tz:TimeZone>(now:DateTime<Tz>)->Option<Bounds> {
    let tz=now.timezone();
    let day=now.date_naive();
    let week=day.checked_sub_days(Days::new(u64::from(day.weekday().num_days_from_monday())))?;
    let month=day.with_day(1)?;
    let start=|date|first_valid(date,|local|tz.from_local_datetime(&local).earliest().map(|t|t.timestamp_millis()));
    // Include a committed report at the captured current millisecond.
    let end_ms=now.timestamp_millis().checked_add(1)?;
    let b=Bounds{day_start_ms:start(day)?,week_start_ms:start(week)?,month_start_ms:start(month)?,end_ms};
    [b.day_start_ms,b.week_start_ms,b.month_start_ms].iter()
        .all(|&v|v>=0 && v<end_ms).then_some(b)
}
