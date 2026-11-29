use super::{button,label,Action,Ids,Intent,Model};
use super::super::model::Selected;
use crate::i18n::t;
use masonry::widgets::Flex;

pub(super) fn position(ticks:i64)->String {
    let seconds=ticks.max(0)/10_000_000;
    format!("{:02}:{:02}",seconds/60,seconds%60)
}

pub(super) fn summary(mut body:Flex,model:&Model)->Flex {
    if model.observation_used {
        let s=model.observation.summary();
        let seconds=s.progress_ms/1000;
        let labels=format!("{}{}",s.distinct_labels,if s.labels_truncated {"+"} else {""});
        body=body.with_fixed(label(&t("musicPreview.observationScope")))
            .with_fixed(label(&format!("{}: {:02}:{:02}:{:02}",t("musicPreview.observedTime"),seconds/3600,(seconds/60)%60,seconds%60)))
            .with_fixed(label(&format!("{}: {}",t("musicPreview.observedTracks"),labels)));
    }
    body
}

pub(super) fn toggle(mut body:Flex,model:&Model,selected:&Selected,ids:&mut Ids)->Flex {
    if selected.approved && (model.observing || model.idle()) {
        let key=if model.observing {"musicPreview.stopObservation"} else {"musicPreview.startObservation"};
        body=body.with_fixed(button(&t(key),Action::Worker(Intent::Observe(selected.token,!model.observing)),ids));
    }
    body
}
