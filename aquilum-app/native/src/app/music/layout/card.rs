use super::{content,tabs,title,Ids,Model}; mod viewport; pub(in super::super) use viewport::{card,Viewport};
use crate::{i18n::t,ui::{dialog::header,icons,tokens::size,widgets::IconButton}};
use masonry::{core::{NewWidget,PropertySet},layout::Length,
    properties::{Gap,Padding,types::CrossAxisAlignment},widgets::Flex};

pub(in super::super) fn card_at(model:&Model,offset:f64)->(NewWidget<Flex>,Ids) {
    let close=NewWidget::new(IconButton::new(icons::X,t("musicPreview.close")));
    let mut ids=Ids{close:close.id(),actions:Vec::new(),search:None,seek:None,volume_seek:None,scroll:None,pulse:None};
    let tabs=tabs::bar(model,&mut ids);
    let body=content::body(model,&mut ids);
    let body=NewWidget::new(body).with_props(PropertySet::new()
        .with(Gap::new(Length::px(size::SPACE_8)))
        .with(Padding::all(Length::px(size::DIALOG_PADDING))));
    let mut card=Flex::column().cross_axis_alignment(CrossAxisAlignment::Stretch)
        .with_fixed(header(&title(),if model.maintenance.running() || model.browser.close_blocked(){None}else{Some(close)}));
    if let Some(tabs)=tabs {card=card.with_fixed(tabs);}
    let card=card.with(viewport::mount(body,model,&mut ids,offset),1.0);
    (NewWidget::new(card),ids)
}
