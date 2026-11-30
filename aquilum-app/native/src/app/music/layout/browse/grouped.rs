use super::{Ids,Request,action,choice,label,t,Flex,NewWidget};
use super::super::safe;
use akula_music_storage::external::report::history::groups::GroupPage;
use chrono::{DateTime,Local,Utc};

pub(super) fn mode(mut body:Flex,grouped:bool,ids:&mut Ids)->Flex {
    body=body.with_fixed(NewWidget::new(Flex::row()
        .with_fixed(action(&choice(t("musicPreview.historyModeRaw"),!grouped),Request::Grouped(false),ids))
        .with_fixed(action(&choice(t("musicPreview.historyModeGrouped"),grouped),Request::Grouped(true),ids))));
    if grouped {body=body.with_fixed(label(&t("musicPreview.historyGroupExplanation")));}
    body
}
fn stamp(ms:i64)->String {
    DateTime::<Utc>::from_timestamp_millis(ms).map(|at|at.with_timezone(&Local)
        .format("%Y-%m-%d %H:%M:%S %:z").to_string()).unwrap_or_else(||ms.to_string())
}
pub(super) fn render(mut body:Flex,page:&GroupPage)->Flex {
    for g in &page.entries {
        let meta=[&g.title,&g.artist,&g.album,&g.source].into_iter()
            .filter(|s|!s.trim().is_empty()).map(|s|safe(s)).collect::<Vec<_>>().join(" · ");
        body=body.with_fixed(label(&meta))
            .with_fixed(label(&format!("{} – {}",stamp(g.first.observed_at_ms),stamp(g.last.observed_at_ms))))
            .with_fixed(label(&format!("{}.{:03} s · {}: {}",g.estimated_ms/1000,g.estimated_ms%1000,
                t("musicPreview.historyGroupObservations"),g.observations)));
    }
    body
}
