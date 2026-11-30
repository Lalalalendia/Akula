use super::{Action,Ids,Intent,Model,button,label,observation,reports,maintenance,browse,safe,controls,playback_key};
use crate::i18n::t;
use masonry::{properties::types::CrossAxisAlignment,widgets::Flex};

pub(super) fn body(model:&Model,ids:&mut Ids)->Flex {
    let body=Flex::column().cross_axis_alignment(CrossAxisAlignment::Stretch);
    if model.maintenance.locked(){return maintenance::section(body,model,ids);} if model.browser.active(){return browse::section(body,model,ids);}
    let mut body=body.with_fixed(label(&t("musicPreview.description")))
        .with_fixed(button(&t("musicPreview.openOfficial"),Action::OpenOfficial,ids))
        .with_fixed(label(&t(model.notice.key())));
    if model.pending.is_some() {
        body=body.with_fixed(label(&t("musicPreview.waiting")));
    }
    if model.idle() {
        body=body.with_fixed(button(&t("musicPreview.list"),Action::Worker(Intent::List),ids));
    }
    if let Some(selected)=model.selected.as_ref() {
        let s=&selected.status;
        for (key,value) in [("musicPreview.track",&s.title),("musicPreview.artist",&s.artist),("musicPreview.album",&s.album),("musicPreview.source",&s.source)] {
            body=body.with_fixed(label(&format!("{}: {}",t(key),safe(value))));
        }
        body=body.with_fixed(label(&format!("{} · {}",t(playback_key(s.playback)),observation::position(s.position_ticks))));
        if model.idle() {
            if !selected.approved {
                body=body.with_fixed(label(&t("musicPreview.confirmHint")))
                    .with_fixed(button(&t("musicPreview.confirm"),Action::Worker(Intent::Confirm(selected.token)),ids));
            } else {
                for (key,cmd) in controls(s) {
                    body=body.with_fixed(button(&t(key),Action::Worker(Intent::Control(selected.token,cmd)),ids));
                }
            }
            body=body.with_fixed(button(&t("musicPreview.refresh"),Action::Worker(Intent::Status(selected.token)),ids));
        }
    } else if model.idle() && let Some((listing,names))=&model.listing {
        if names.is_empty(){body=body.with_fixed(label(&t("musicPreview.empty")));}
        for (i,name) in names.iter().enumerate() {
            body=body.with_fixed(button(&format!("{}: {}",i+1,safe(name)),Action::Worker(Intent::Select(*listing,i)),ids));
        }
    }
    if let Some(selected)=model.selected.as_ref(){body=observation::toggle(body,model,selected,ids);}
    browse::offer(maintenance::section(reports::section(observation::summary(body,model),model,ids),model,ids),model,ids)
}
