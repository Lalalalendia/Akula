//! Keep navigation outside the scroll area so history never buries the player.
use super::{Action,Ids,Intent,Model,button};
use super::super::model::Section;
use crate::{i18n::t,ui::tokens::size};
use masonry::{core::{NewWidget,PropertySet},layout::Length,properties::{Gap,Padding},widgets::Flex};

pub(super) fn bar(model:&Model,ids:&mut Ids)->Option<NewWidget<Flex>> {
    if model.maintenance.locked() || model.browser.active(){return None;}
    let mut row=Flex::row();
    for (section,key) in [(Section::Player,"musicPreview.tabPlayer"),
        (Section::Catalog,"musicPreview.tabCatalog"),(Section::History,"musicPreview.tabHistory")] {
        let name=t(key);
        let caption=if section==model.section{format!("• {name}")}else{name};
        row=row.with(button(&caption,Action::Worker(Intent::Show(section)),ids),1.0);
    }
    Some(NewWidget::new(row).with_props(PropertySet::new()
        .with(Gap::new(Length::px(size::SPACE_8))).with(Padding::all(Length::px(size::SPACE_8)))))
}
