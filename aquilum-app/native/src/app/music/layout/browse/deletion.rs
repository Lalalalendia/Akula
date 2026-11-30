use super::{Ids,Request,action,label,t,Flex};
use super::super::super::browse::{DeleteState,View};
use super::super::safe;
use chrono::{DateTime,Local,Utc};

pub(super) fn locked(mut body:Flex,v:&View,ids:&mut Ids)->Flex {
    match v.deletion {
        DeleteState::Running=>body.with_fixed(label(&t("musicPreview.historyDeleteRunning"))),
        DeleteState::Confirm{token,key}=>{
            body=body.with_fixed(label(&t("musicPreview.historyDeleteQuestion")));
            if let Some(r)=v.deletion_row(key) {
                let stamp=DateTime::<Utc>::from_timestamp_millis(key.observed_at_ms)
                    .map(|at|at.with_timezone(&Local).format("%Y-%m-%d %H:%M:%S %:z").to_string())
                    .unwrap_or_else(||key.observed_at_ms.to_string());
                body=body.with_fixed(label(&format!("{stamp} · {}.{:03} s",r.estimated_ms/1000,r.estimated_ms%1000)))
                    .with_fixed(label(&[&r.title,&r.artist,&r.album,&r.source].into_iter()
                        .filter(|s|!s.trim().is_empty()).map(|s|safe(s)).collect::<Vec<_>>().join(" · ")))
                    .with_fixed(action(&t("musicPreview.historyDeleteConfirm"),Request::ConfirmDelete(token),ids));
            }
            body.with_fixed(action(&t("musicPreview.historyDeleteCancel"),Request::CancelDelete(token),ids))
        }
        _=>body,
    }
}
pub(super) fn status(body:Flex,v:&View)->Flex {
    let key=match v.deletion {
        DeleteState::Done(true)=>"musicPreview.historyDeleteDone",
        DeleteState::Done(false)=>"musicPreview.historyDeleteMissing",
        DeleteState::Failed=>"musicPreview.historyDeleteFailed",
        _=>return body,
    };
    body.with_fixed(label(&t(key)))
}
