use super::{Action,Ids,Intent,Model,button,label};
use super::super::maintenance::{Request,View,can_arm};
use crate::i18n::t;
use masonry::widgets::Flex;

fn action(text:&str,request:Request,ids:&mut Ids)->masonry::core::NewWidget<crate::ui::widgets::TextButton> {
    button(&t(text),Action::Worker(Intent::Maintenance(request)),ids)
}
pub(super) fn section(mut body:Flex,model:&Model,ids:&mut Ids)->Flex {
    let v=model.maintenance;
    if v==View::Unavailable{return body;}
    body=body.with_fixed(label(&t("musicPreview.clearTitle")));
    match v {
        View::Confirm(token)=>return body.with_fixed(label(&t("musicPreview.clearWarning")))
            .with_fixed(action("musicPreview.clearConfirm",Request::Confirm(token),ids))
            .with_fixed(action("musicPreview.clearCancel",Request::Cancel(token),ids)),
        View::Running=>return body.with_fixed(label(&t("musicPreview.clearRunning"))),
        View::Done(r)=>{
            body=body.with_fixed(label(&format!("{}: {}",t("musicPreview.clearRemoved"),r.observations_deleted)));
        }
        View::Busy=>body=body.with_fixed(label(&t("musicPreview.clearBusy"))),
        View::Failed=>body=body.with_fixed(label(&t("musicPreview.clearFailed"))),
        _=>{},
    }
    if can_arm(model) {
        body.with_fixed(action("musicPreview.clearArm",Request::Arm,ids))
    }else{
        body.with_fixed(label(&t("musicPreview.clearStopFirst")))
    }
}
