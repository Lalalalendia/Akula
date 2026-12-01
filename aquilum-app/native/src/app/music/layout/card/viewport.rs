//! Retain the current scroll offset across card rebuilds on the same tab.
use super::{Ids,Model,card_at};
use super::super::super::model::Section;
use crate::ui::{handle::Handle,scroll::ScrollArea};
use masonry::{app::RenderRoot,core::NewWidget,widgets::Flex};

pub(in super::super::super) struct Viewport {
    handle:Handle<ScrollArea<Flex>>,
    section:Section,
}
fn normal(model:&Model)->Option<Section>{
    (!model.browser.active() && !model.maintenance.locked()).then_some(model.section)
}

impl Viewport {
    pub(in super::super::super) fn offset(&self,root:&RenderRoot,model:&Model)->f64 {
        // A tab switch, nested history view, or detached catalog page
        // starts at the top. Do not query a removed widget.
        if normal(model)!=Some(self.section){return 0.0;}
        self.handle.get(root).map_or(0.0,|widget|widget.offset())
    }
}
pub(super) fn mount(body:NewWidget<Flex>,model:&Model,ids:&mut Ids,offset:f64)->NewWidget<ScrollArea<Flex>> {
    let scroll=NewWidget::new(ScrollArea::new(body).at(if offset.is_finite(){offset.max(0.0)}else{0.0}));
    ids.scroll=normal(model).map(|section|Viewport{handle:Handle::of(&scroll),section});
    scroll
}
pub(in super::super::super) fn card(model:&Model)->(NewWidget<Flex>,Ids){
    card_at(model,0.0)
}
