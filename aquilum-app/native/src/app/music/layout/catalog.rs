use super::{Action,Ids,Model,button,label};
use super::super::catalog::{current_query,Mode};
use crate::i18n::t;
use masonry::widgets::Flex;

pub(super) fn intro(mut body:Flex,model:&Model,ids:&mut Ids)->Flex {
    body=body.with_fixed(button(&t("musicNative.title"),Action::NativeCatalog,ids))
        .with_fixed(label(&t("musicPreview.description")))
        .with_fixed(button(&t("musicPreview.openOfficial"),Action::OpenOfficial,ids));
    for (key,action) in [(Mode::Search.title(),Action::Catalog(Mode::Search)),(Mode::Link.title(),Action::Catalog(Mode::Link)),("musicCollection.title",Action::Collection)] {body=body.with_fixed(button(&t(key),action,ids));}
    if current_query(model).is_some(){
        body=body.with_fixed(button(&t("musicCatalog.current"),Action::Catalog(Mode::Current),ids));
    }
    body
}
