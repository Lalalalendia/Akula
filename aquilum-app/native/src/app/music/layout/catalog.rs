use super::{Action,Ids,Model,button,label};
use super::super::catalog::current_query;
use crate::i18n::t;
use masonry::widgets::Flex;

pub(super) fn intro(mut body:Flex,model:&Model,ids:&mut Ids)->Flex {
    body=body.with_fixed(label(&t("musicPreview.description")))
        .with_fixed(button(&t("musicPreview.openOfficial"),Action::OpenOfficial,ids))
        .with_fixed(button(&t("musicCatalog.open"),Action::Catalog(false),ids));
    if current_query(model).is_some(){
        body=body.with_fixed(button(&t("musicCatalog.current"),Action::Catalog(true),ids));
    }
    body
}
