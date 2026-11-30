use super::{button,label,Action,Ids,Intent};
use super::super::super::reports::{Request,View};
use crate::i18n::t;
use chrono::{DateTime,Utc};
use masonry::widgets::Flex;

fn duration(ms:i64)->String {
    let seconds=ms/1000;
    format!("{:02}:{:02}:{:02}",seconds/3600,(seconds/60)%60,seconds%60)
}
pub(super) fn section(mut body:Flex,v:&View,ids:&mut Ids)->Flex {
    let Some(activity)=v.activity() else{return body;};
    body=body.with_fixed(label(&format!("{}: {}",t("musicPreview.activitySessions"),activity.sessions)))
        .with_fixed(label(&format!("{}: {}",t("musicPreview.activitySources"),activity.sources)))
        .with_fixed(label(&format!("{}: {}",t("musicPreview.activityDays"),activity.active_utc_days)));
    let key=if v.activity_open{"musicPreview.activityHide"}else{"musicPreview.activityShow"};
    body=body.with_fixed(button(&t(key),Action::Worker(Intent::Report(Request::Activity(!v.activity_open))),ids));
    if !v.activity_open {return body;}
    let Some(report)=v.report.as_ref() else{return body;};
    let days=&report.activity.recent_utc;
    body=body.with_fixed(label(&t("musicPreview.activityExplanation")));
    let active=days.iter().filter(|d|d.observations>0).count();
    let max=days.iter().map(|d|d.estimated_ms).max().unwrap_or(0);
    // The total may exceed a single civil day when independently recorded
    // sessions overlap. Show credited sums, not an inferred wall-clock interval.
    let total=days.iter().fold(0_i64,|sum,d|sum.saturating_add(d.estimated_ms));
    body=body.with_fixed(label(&format!("{}: {} / {}",t("musicPreview.activityRecentDays"),active,days.len())))
        .with_fixed(label(&format!("{}: {}",t("musicPreview.activityRecentTotal"),duration(total))))
        .with_fixed(label(&format!("{}: {}",t("musicPreview.activityPeak"),duration(max))));
    for day in days.iter().rev() {
        let date=DateTime::<Utc>::from_timestamp_millis(day.utc_start_ms)
            .map(|at|at.format("%Y-%m-%d").to_string()).unwrap_or_else(||day.utc_start_ms.to_string());
        // Relative bars preserve tiny nonzero activity; use a fixed maximum
        // width and widen arithmetic before multiplying.
        let width=if max>0 && day.estimated_ms>0 {
            ((i128::from(day.estimated_ms)*16+i128::from(max)-1)/i128::from(max)) as usize
        }else{0};
        let bar="■".repeat(width.min(16));
        body=body.with_fixed(label(&format!("{date} · {}  {bar}",duration(day.estimated_ms))));
    }
    body
}
