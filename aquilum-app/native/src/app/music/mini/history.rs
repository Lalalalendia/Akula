use super::super::{history::Phase,layout::{self,Action,Ids},model::{Intent,Model}};
use crate::i18n::t;
use masonry::widgets::Flex;

/// The close action has different consequences when a consented writer owns
/// history. Its accessible label describes the continuation explicitly.
pub(super) fn close_key(model:&Model)->&'static str {
    match model.history.phase {
        Phase::Recording|Phase::Opening=>"musicPreview.miniHideRecording",
        Phase::Draining=>"musicPreview.miniHideDraining",
        _=>"musicPreview.miniClose",
    }
}

pub(super) fn status(mut meta:Flex,model:&Model,ids:&mut Ids)->Flex {
    let key=match model.history.phase {
        Phase::Unavailable|Phase::Idle=>return meta,
        Phase::Opening=>"musicPreview.historyOpening",
        Phase::Recording=>"musicPreview.historyRecording",
        Phase::Draining=>"musicPreview.miniHideDraining",
        Phase::Saved=>"musicPreview.historySaved",
        Phase::Failed=>"musicPreview.historyFailed",
    };
    meta=meta.with_fixed(layout::label(&t(key)));
    if model.observing && let Some(s)=model.selected.as_ref().filter(|s|s.approved) {
        meta=meta.with_fixed(layout::button(&t("musicPreview.stopObservation"),Action::Worker(Intent::Observe(s.token,false)),ids));
    }
    meta
}
