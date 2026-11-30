use super::{Flex,label,Ids,Request,action,t};
use super::super::safe;
use chrono::{DateTime,Local,Utc};
use akula_music_storage::external::report::history::HistoryPage;

pub(super) fn render(mut body:Flex,page:&HistoryPage,ids:&mut Ids)->Flex {
    for r in &page.entries {
        let time=DateTime::<Utc>::from_timestamp_millis(r.key.observed_at_ms)
            .map(|at|at.with_timezone(&Local).format("%Y-%m-%d %H:%M:%S %:z").to_string())
            .unwrap_or_else(||r.key.observed_at_ms.to_string());
        let meta=[&r.title,&r.artist,&r.album,&r.source].into_iter()
            .filter(|s|!s.trim().is_empty()).map(|s|safe(s)).collect::<Vec<_>>().join(" · ");
        body=body.with_fixed(label(&format!("{time} · {}.{:03} s",r.estimated_ms/1000,r.estimated_ms%1000)))
            .with_fixed(label(&meta)).with_fixed(action(&t("musicPreview.historyDeleteOne"),Request::ArmDelete(r.key),ids));
    }
    body
}
