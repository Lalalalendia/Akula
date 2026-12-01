use super::{View,collection,view,native};
use super::super::Mode;
use masonry::{core::NewWidget,widgets::Flex};

impl View {
    pub(in super::super::super) fn card(mode:Mode,initial:&str)->(NewWidget<Flex>,Self) {
        let (card,view)=view::View::card(mode,initial);(card,Self::Browser(view))
    }
    pub(in super::super::super) fn native()->(NewWidget<Flex>,Self) {
        let (card,page)=native::Page::open();(card,Self::Native(Box::new(page)))
    }
    pub(in super::super::super) fn collection()->(NewWidget<Flex>,Self) {
        let (card,page)=collection::Page::new(true);(card,Self::Collection(page))
    }
}
