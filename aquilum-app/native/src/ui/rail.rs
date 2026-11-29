use masonry::core::{NewWidget, PropertySet, Widget, WidgetId};
use masonry::kurbo::Axis;
use masonry::layout::Length;
use masonry::properties::types::CrossAxisAlignment;
use masonry::properties::{Gap, Padding};
use masonry::widgets::{Flex, SizedBox};

use super::frame::{border, on_header, on_sidebar};
use super::handle::Handle;
use super::tokens::size;
use super::widgets::{Collapse, IconButton, Slot};
use super::{icons, style};
use crate::i18n;
mod tools;

pub(super) struct Rail {
    pub(super) widget: NewWidget<Collapse>,
    pub(super) handle: Handle<Collapse>,
    pub(super) toggle_sidebar: WidgetId,
    pub(super) search_button: WidgetId,
    pub(super) home_slot: Handle<Slot>,
    pub(super) home_button: Option<WidgetId>,
    pub(super) graph_button: Option<WidgetId>,
    pub(super) transfer_button: WidgetId,
    #[cfg(all(windows, feature = "music-control-preview", not(feature = "installed")))] pub(super) music_button: WidgetId,
}

pub fn home_widget(show: bool) -> (NewWidget<dyn Widget>, Option<WidgetId>) {
    if !show {
        return (NewWidget::new(SizedBox::empty().height(Length::ZERO)).erased(), None);
    }
    let button = NewWidget::new(IconButton::new(icons::HOUSE, i18n::t("rail.home")));
    let id = button.id();
    (button.erased(), Some(id))
}

pub fn sidebar_label(open: bool) -> &'static str {
    if open { "rail.hideSidebar" } else { "rail.showSidebar" }
}

pub(super) fn rail(sidebar_open: bool, home: bool, focus_mode: bool) -> Rail {
    let toggle = NewWidget::new(IconButton::new(icons::PANEL_LEFT, i18n::t(sidebar_label(sidebar_open))));
    let toggle_sidebar = toggle.id();
    let built = tools::build(home);
    let header = SizedBox::new(toggle);
    let header = NewWidget::new(header.height(Length::px(size::TABS_HEIGHT))).with_props(PropertySet::new().with(Padding::all(Length::px(size::SPACE_4)))).with_class(style::TABS);
    let tools = NewWidget::new(built.content).with_props(
        PropertySet::new()
            .with(Gap::new(Length::px(size::SPACE_4)))
            .with(Padding::from_vh(Length::px(size::SPACE_8), Length::px(size::SPACE_4))),
    );
    let tools = Flex::row().cross_axis_alignment(CrossAxisAlignment::Stretch).with(tools, 1.0).with_fixed(border(Axis::Vertical, on_sidebar));
    let rail = Flex::column()
        .cross_axis_alignment(CrossAxisAlignment::Stretch)
        .with_fixed(header)
        .with_fixed(border(Axis::Horizontal, on_header))
        .with(NewWidget::new(tools), 1.0);
    let rail = NewWidget::new(rail).with_class(style::SIDEBAR).erased();
    let widget = Collapse::new(rail, size::SIDEBAR_RAIL_WIDTH, !focus_mode, !focus_mode, on_sidebar);
    let handle = Handle::of(&widget);
    Rail { widget, handle, toggle_sidebar, search_button: built.search_button, home_slot: built.home_slot, home_button: built.home_button, graph_button: built.graph_button, transfer_button: built.transfer_button, #[cfg(all(windows, feature = "music-control-preview", not(feature = "installed")))] music_button: built.music_button }
}
