use super::{Action,Ids,Intent,Model,button,label,catalog,observation,reports,maintenance,browse,safe,player};
use crate::i18n::t;
use masonry::{properties::types::CrossAxisAlignment,widgets::Flex};

pub(super) fn body(model:&Model,ids:&mut Ids)->Flex {
    let body=Flex::column().cross_axis_alignment(CrossAxisAlignment::Stretch);
    if model.maintenance.locked(){return maintenance::section(body,model,ids);} if model.browser.active(){return browse::section(body,model,ids);}
    let mut body=catalog::intro(body,model,ids).with_fixed(label(&t(model.notice.key())));
    if model.pending.is_some() {
        body=body.with_fixed(label(&t("musicPreview.waiting")));
    }
    if model.idle() {
        body=body.with_fixed(button(&t("musicPreview.list"),Action::Worker(Intent::List),ids));
    } else if model.can_reconnect() {
        body=body.with_fixed(button(&t("musicPreview.reconnect"),Action::Worker(Intent::Reconnect),ids));
    }
    if let Some(selected)=model.selected.as_ref() {
        body=player::section(body,model,selected,ids);
    } else if model.idle() && let Some((listing,names))=&model.listing {
        if names.is_empty(){body=body.with_fixed(label(&t("musicPreview.empty")));}
        for (i,name) in names.iter().enumerate() {
            body=body.with_fixed(button(&format!("{}: {}",i+1,safe(name)),Action::Worker(Intent::Select(*listing,i)),ids));
        }
    }
    if let Some(selected)=model.selected.as_ref(){body=observation::toggle(body,model,selected,ids);}
    browse::offer(maintenance::section(reports::section(observation::summary(body,model),model,ids),model,ids),model,ids)
}
