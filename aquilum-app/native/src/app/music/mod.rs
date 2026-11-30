//! Explicit Windows external-player control and opt-in estimated local history.
#![deny(warnings)]
mod controller; mod mini;
mod layout;
mod model; mod history; mod popup; mod reports; mod background; mod maintenance; mod browse; pub(super) use background::Background;
#[cfg(test)] mod tests;

use crate::ui::dialog::Modal;
use masonry::{app::RenderRoot,core::WidgetId};
use controller::Controller;
use layout::Ids;

pub(super) struct MusicPopup {
    layer:WidgetId,
    ids:Ids,
    controller:Controller, closing:bool,
}
impl MusicPopup {
    fn refresh(&mut self,root:&mut RenderRoot) {
        let (card,ids)=layout::card(&self.controller.model);
        root.edit_widget(self.layer,|mut widget|Modal::set_card(&mut widget.downcast(),card,&layout::title()));
        self.ids=ids;
        root.focus_on(Some(self.layer));
    }
}
