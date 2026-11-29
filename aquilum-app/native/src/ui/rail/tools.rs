use super::{Handle, Slot, home_widget, icons, i18n};
use crate::ui::widgets::IconButton;
use masonry::core::{NewWidget, WidgetId};
use masonry::properties::types::CrossAxisAlignment;
use masonry::widgets::Flex;

pub(super) struct Built {
    pub(super) content: Flex,
    pub(super) home_slot: Handle<Slot>,
    pub(super) home_button: Option<WidgetId>,
    pub(super) graph_button: Option<WidgetId>,
    pub(super) transfer_button: WidgetId,
    pub(super) search_button: WidgetId,
    #[cfg(all(windows, feature = "music-control-preview", not(feature = "installed")))]
    pub(super) music_button: WidgetId,
}

pub(super) fn build(home: bool) -> Built {
    let (home, home_button) = home_widget(home);
    let home = Slot::fit(home);
    let home_slot = Handle::of(&home);
    let graph = NewWidget::new(IconButton::new(icons::NETWORK, i18n::t("rail.graph")));
    let graph_button = Some(graph.id());
    let transfer = NewWidget::new(IconButton::new(icons::UPLOAD, i18n::t("transfer.title")));
    let transfer_button = transfer.id();
    let search = NewWidget::new(IconButton::new(icons::SEARCH, i18n::t("rail.search")));
    let search_button = search.id();
    let content = Flex::column().cross_axis_alignment(CrossAxisAlignment::Center)
        .with_fixed(search).with_fixed(home).with_fixed(graph).with_fixed(transfer);
    #[cfg(all(windows, feature = "music-control-preview", not(feature = "installed")))]
    let (content, music_button) = {
        const MUSIC: icons::Icon=icons::Icon::lucide(&[
            icons::Shape::Path("M9 18V5l12-2v13"),
            icons::Shape::Circle { cx:6.0, cy:18.0, r:3.0 },
            icons::Shape::Circle { cx:18.0, cy:16.0, r:3.0 },
        ]);
        let music=NewWidget::new(IconButton::new(MUSIC,i18n::t("musicPreview.title")));
        let id=music.id();
        (content.with_fixed(music),id)
    };
    Built { content, home_slot, home_button, graph_button, transfer_button, search_button,
        #[cfg(all(windows, feature = "music-control-preview", not(feature = "installed")))] music_button }
}
