use super::{button,label,Action,Ids,Intent,Model,Selected};
use super::super::super::{history::Phase,background::can_park};
use crate::i18n::t;
use masonry::widgets::Flex;

pub(in super::super) fn status(mut body:Flex,model:&Model)->Flex {
    let v=model.history;
    let key=match v.phase {
        Phase::Unavailable|Phase::Idle=>return body,
        Phase::Opening=>"musicPreview.historyOpening",
        Phase::Recording=>"musicPreview.historyRecording",
        Phase::Draining=>"musicPreview.historyDraining",
        Phase::Saved=>"musicPreview.historySaved",
        Phase::Failed=>"musicPreview.historyFailed",
    };
    body=body.with_fixed(label(&t(key)));
    body.with_fixed(label(&format!("{}: {}/{}",t("musicPreview.historyCommitted"),v.committed,v.admitted)))
}

pub(super) fn offer(mut body:Flex,model:&Model,selected:&Selected,ids:&mut Ids)->Flex {
    if selected.approved && model.idle() && !model.observing && model.history.can_start() {
        body=body.with_fixed(label(&t("musicPreview.historyConsent")))
            .with_fixed(button(&t("musicPreview.startHistory"),Action::Worker(Intent::Persist(selected.token)),ids));
    }
    if can_park(model) {body=body.with_fixed(label(&t("musicPreview.backgroundHint"))).with_fixed(button(&t("musicPreview.continueBackground"),Action::Background,ids));} body
}
