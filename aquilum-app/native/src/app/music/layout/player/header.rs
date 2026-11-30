use super::super::{label,safe};
use akula_music::external::MediaStatus;
use crate::{i18n::t,ui::{tokens::size,widgets::MusicArtwork}};
use masonry::{core::{NewWidget,PropertySet},layout::Length,properties::{Gap,types::CrossAxisAlignment},widgets::Flex};

pub(super) fn metadata(s:&MediaStatus)->NewWidget<Flex> {
    let mut meta=Flex::column().cross_axis_alignment(CrossAxisAlignment::Stretch);
    for (key,value) in [("musicPreview.track",&s.title),("musicPreview.artist",&s.artist),
        ("musicPreview.album",&s.album),("musicPreview.source",&s.source)] {
        meta=meta.with_fixed(label(&format!("{}: {}",t(key),safe(value))));
    }
    let cover=MusicArtwork::new(s.artwork.as_ref(),&t("musicPreview.artwork"));
    NewWidget::new(Flex::row().with_fixed(cover).with(NewWidget::new(meta),1.0))
        .with_props(PropertySet::new().with(Gap::new(Length::px(size::SPACE_8))))
}
