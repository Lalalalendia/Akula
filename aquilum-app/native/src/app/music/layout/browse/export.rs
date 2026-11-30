use super::{Action,Ids,Request,button,label,action,t,Flex,NewWidget};
use super::super::super::browse::ExportState;
use akula_music_storage::external::report::history::export::Format;

pub(super) fn running(mut body:Flex,state:ExportState,ids:&mut Ids)->Flex {
    let key=if state==ExportState::Canceling{"musicPreview.historyExportCanceling"}else{"musicPreview.historyExportRunning"};
    body=body.with_fixed(label(&t(key)));
    if state==ExportState::Running {body=body.with_fixed(action(&t("musicPreview.historyExportCancel"),Request::CancelExport,ids));}
    body
}
pub(super) fn controls(mut body:Flex,state:ExportState,ids:&mut Ids)->Flex {
    match state {
        ExportState::Done(rows)=>body=body.with_fixed(label(&format!("{}: {rows}",t("musicPreview.historyExportDone")))),
        ExportState::Failed=>body=body.with_fixed(label(&t("musicPreview.historyExportFailed"))),
        ExportState::Canceled=>body=body.with_fixed(label(&t("musicPreview.historyExportCanceled"))),
        _=>{},
    }
    body=body.with_fixed(NewWidget::new(Flex::row()
        .with_fixed(button(&t("musicPreview.historyExportCsv"),Action::Export(Format::Csv),ids))
        .with_fixed(button(&t("musicPreview.historyExportJson"),Action::Export(Format::Json),ids))));
    body
}
