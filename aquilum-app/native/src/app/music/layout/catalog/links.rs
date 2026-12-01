use super::{Action,Ids,Model,Mode,button,label,t,Flex,current_query};
pub(in super::super) fn native_offer(body:Flex,model:&Model,ids:&mut Ids)->Flex{
    if model.observing||model.history.busy(){body.with_fixed(label(&t("musicNative.stopRecordingFirst")))}
    else{body.with_fixed(button(&t("musicNative.title"),Action::NativeCatalog,ids))}
}
pub(super) fn offer(mut body:Flex,model:&Model,ids:&mut Ids)->Flex{
    body=native_offer(body,model,ids);
    for (key,action) in [(Mode::Search.title(),Action::Catalog(Mode::Search)),(Mode::Link.title(),Action::Catalog(Mode::Link)),("musicCollection.title",Action::Collection)] {
        body=body.with_fixed(button(&t(key),action,ids));
    }
    if current_query(model).is_some(){
        body=body.with_fixed(button(&t("musicCatalog.current"),Action::Catalog(Mode::Current),ids));
    }
    body
}
