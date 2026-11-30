//! Explicit Windows external-player control and opt-in estimated local history.
#![deny(warnings)]
mod controller; mod mini; mod catalog;
mod layout;
mod model; mod history; mod popup; mod reports; mod background; mod maintenance; mod browse; pub(super) use background::Background;
#[cfg(test)] mod tests;

use masonry::core::WidgetId;
use controller::Controller;
use layout::Ids;

pub(super) struct MusicPopup {
    layer:WidgetId,
    ids:Ids,
    controller:Controller, closing:bool, catalog:Option<catalog::View>,
}
