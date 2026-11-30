use super::View;
use chrono::{DateTime,FixedOffset,Utc};
use akula_music_storage::external::report::dashboard::activity::PeriodActivity;

impl View {
    pub(in super::super) fn activity(&self)->Option<&PeriodActivity> {
        Some(&self.report.as_ref()?.activity.periods[self.period.index()])
    }
    pub(in super::super) fn as_of(&self)->Option<String> {
        let timestamp=self.report.as_ref()?.report.bounds.end_ms.checked_sub(1)?;
        let offset=FixedOffset::east_opt(self.offset_seconds)?;
        Some(DateTime::<Utc>::from_timestamp_millis(timestamp)?.with_timezone(&offset)
            .format("%Y-%m-%d %H:%M:%S %:z").to_string())
    }
}
