use super::{Ids,Model,catalog,maintenance,browse};
use super::super::model::Section;
use masonry::{properties::types::CrossAxisAlignment,widgets::Flex};
mod discovery; mod sections;

pub(super) fn body(model:&Model,ids:&mut Ids)->Flex {
    let body=Flex::column().cross_axis_alignment(CrossAxisAlignment::Stretch);
    if model.maintenance.locked(){return maintenance::section(body,model,ids);}
    if model.browser.active(){return browse::section(body,model,ids);}
    match model.section {
        Section::Player=>sections::player(body,model,ids),
        Section::Catalog=>catalog::intro(body,model,ids),
        Section::History=>sections::history(body,model,ids),
    }
}
