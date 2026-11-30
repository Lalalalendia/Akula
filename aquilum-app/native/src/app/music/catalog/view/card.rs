use super::{View,Mode,Handle};
use super::super::super::layout;
use crate::{i18n::t,ui::{dialog,search,widgets::{TextButton,Variant},tokens::size}};
use masonry::{core::{NewWidget,PropertySet},layout::Length,
    properties::{Gap,Padding,types::CrossAxisAlignment},widgets::Flex};

impl View {
    pub(in super::super::super) fn card(mode:Mode,initial:&str)->(NewWidget<Flex>,Self) {
        let (entry,field,placeholder)=search::field(initial,t(mode.hint()));
        let submit=NewWidget::new(TextButton::new(t(mode.submit()),Variant::Primary));
        let back=NewWidget::new(TextButton::new(t("musicCatalog.back"),Variant::Ghost));
        let message=layout::label(&t(mode.rule()));
        let view=Self{field,placeholder,message:Handle::of(&message),submit:submit.id(),back:back.id(),
            mode,target:mode.target(initial)};
        let body=Flex::column().cross_axis_alignment(CrossAxisAlignment::Stretch)
            .with_fixed(layout::label(&t(mode.explanation()))).with_fixed(entry)
            .with_fixed(message).with_fixed(submit).with_fixed(back);
        let card=Flex::column().cross_axis_alignment(CrossAxisAlignment::Stretch)
            .with_fixed(dialog::header(&t(mode.title()),None::<NewWidget<TextButton>>))
            .with_fixed(NewWidget::new(body).with_props(PropertySet::new()
                .with(Gap::new(Length::px(size::SPACE_8))).with(Padding::all(Length::px(size::DIALOG_PADDING)))));
        (NewWidget::new(card),view)
    }
}
