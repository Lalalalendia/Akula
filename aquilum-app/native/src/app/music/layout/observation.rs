use super::{button,label,Action,Ids,Intent,Model};
use super::super::model::Selected;
use crate::i18n::t;
use masonry::widgets::Flex;
mod history; mod summary;

pub(super) fn position(ticks:i64)->String {
    let seconds=ticks.max(0)/10_000_000;
    format!("{:02}:{:02}",seconds/60,seconds%60)
}

pub(super) use {summary::summary,history::status as recording_status};
pub(super) fn toggle(mut body:Flex,model:&Model,selected:&Selected,ids:&mut Ids)->Flex {
    if selected.approved && (model.observing || (model.idle() && !model.history.busy())) {
        let key=if model.observing {"musicPreview.stopObservation"} else {"musicPreview.startObservation"};
        body=body.with_fixed(button(&t(key),Action::Worker(Intent::Observe(selected.token,!model.observing)),ids));
    }
    history::offer(body,model,selected,ids)
}
