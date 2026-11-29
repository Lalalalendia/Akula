use super::{label,Model};
use crate::i18n::t;
use masonry::widgets::Flex;

pub(in super::super) fn summary(mut body:Flex,model:&Model)->Flex {
    if model.observation_used {
        let s=model.observation.summary();
        let seconds=s.progress_ms/1000;
        let labels=format!("{}{}",s.distinct_labels,if s.labels_truncated {"+"} else {""});
        body=body.with_fixed(label(&t("musicPreview.observationScope")))
            .with_fixed(label(&format!("{}: {:02}:{:02}:{:02}",t("musicPreview.observedTime"),seconds/3600,(seconds/60)%60,seconds%60)))
            .with_fixed(label(&format!("{}: {}",t("musicPreview.observedTracks"),labels)));
    }
    super::history::status(body,model)
}

