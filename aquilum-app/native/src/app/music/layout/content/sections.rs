use super::super::{Action,Ids,Intent,Model,button,label,observation,reports,maintenance,browse,safe,player,mixer};
use super::super::super::model::Notice;
use super::discovery;
use crate::i18n::t;
use masonry::widgets::Flex;

pub(super) fn player(mut body:Flex,model:&Model,ids:&mut Ids)->Flex {
    body=body.with_fixed(button(&t("musicNative.title"),Action::NativeCatalog,ids));
    if model.selected.is_none() {
        body=body.with_fixed(label(&t("musicPreview.description")));
    }
    if model.selected.is_none() || model.notice!=Notice::Ready {
        body=body.with_fixed(label(&t(model.notice.key())));
    }
    if model.pending.is_some(){body=body.with_fixed(label(&t("musicPreview.waiting")));}
    // With a selected session, the current track and transport take priority.
    // Discovery is still accessible, but below the active player.
    if let Some(selected)=model.selected.as_ref(){
        body=player::section(body,model,selected,ids);
        body=mixer::section(body,model,ids);
        body=discovery::offer(body,model,ids);
        body=observation::toggle(body,model,selected,ids);
    }else{
        body=discovery::offer(body,model,ids);
        if model.idle() && let Some((listing,names))=&model.listing {
            if names.is_empty(){body=body.with_fixed(label(&t("musicPreview.empty")));}
            for (index,name) in names.iter().enumerate(){
                body=body.with_fixed(button(&format!("{}: {}",index+1,safe(name)),
                    Action::Worker(Intent::Select(*listing,index)),ids));
            }
        }
        body=mixer::section(body,model,ids);
    }
    observation::recording_status(body,model)
}

pub(super) fn history(mut body:Flex,model:&Model,ids:&mut Ids)->Flex {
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
