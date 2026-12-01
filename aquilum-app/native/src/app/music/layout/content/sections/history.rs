use super::{Action,Ids,Intent,Model,button,observation,reports,maintenance,browse};
use crate::i18n::t;
use masonry::widgets::Flex;

pub(in super::super) fn history(mut body:Flex,model:&Model,ids:&mut Ids)->Flex {
    // Keep an explicit stop available without visiting another tab.
    if model.observing && let Some(s)=model.selected.as_ref().filter(|s|s.approved){
        body=body.with_fixed(button(&t("musicPreview.stopObservation"),
            Action::Worker(Intent::Observe(s.token,false)),ids));
    }
    body=observation::summary(body,model);
    body=browse::offer(body,model,ids);
    body=reports::section(body,model,ids);
    maintenance::section(body,model,ids)
}
