use super::model::{Intent,Model};
mod observation; mod catalog; mod reports; mod maintenance; mod content; mod browse; pub(super) mod player; pub(super) mod mixer; mod card; mod tabs; pub(super) mod quiet; pub(super) mod pulse; pub(super) use card::{card,card_at,Viewport};
use akula_music::external::{Control,MediaStatus};
use masonry::{accesskit::Role,core::{NewWidget,WidgetId},kurbo::Size};
use crate::i18n::t;
use crate::ui::{dialog::{CardSize,Modal},text::selectable,
    tokens::size,widgets::{Label,Leading,TextButton,Variant}};

#[derive(Clone,Copy)]
pub(super) enum Action {Worker(Intent),OpenOfficial,NativeCatalog,Catalog(super::catalog::Mode),Collection,Background,Mini,Export(akula_music_storage::external::report::history::export::Format)}

pub(super) struct Ids {
    pub(super) close:WidgetId,
    pub(super) actions:Vec<(WidgetId,Action)>, pub(super) search:Option<browse::SearchField>, pub(super) seek:Option<(WidgetId,akula_music::external::worker::Token)>, pub(super) volume_seek:Option<(WidgetId,akula_music::external::worker::Token)>, pub(super) scroll:Option<Viewport>, pub(super) pulse:Option<pulse::View>,
}

pub(super) fn title()->String {t("musicPreview.title")}
fn card_size(room:Size)->Size {Size::new(room.width.min(640.0),room.height.min(550.0))}

pub(super) fn dialog(model:&Model)->(NewWidget<Modal>,Ids) {
    let (card,ids)=card(model);
    (Modal::new(card,&title(),CardSize::Window(card_size),Role::Dialog,false),ids)
}

pub(super) fn button(text:&str,action:Action,ids:&mut Ids)->NewWidget<TextButton> {
    let button=NewWidget::new(TextButton::new(text,Variant::Ghost));
    ids.actions.push((button.id(),action));
    button
}
pub(super) fn label(text:&str)->NewWidget<Label> {
    selectable(text,|theme|theme.text_secondary,None,Leading::Px(size::SIZE_20 as f32))
}

pub(super) fn safe(text:&str)->String {
    text.chars().take(240).map(|c|if c.is_control() || matches!(c,'\u{202a}'..='\u{202e}'|'\u{2066}'..='\u{2069}'){' '}else{c}).collect()
}
fn playback_key(status:&str)->&'static str {
    match status {"playing"=>"musicPreview.playing","paused"=>"musicPreview.paused",
        "stopped"=>"musicPreview.stopped",_=>"musicPreview.unknown"}
}
pub(super) fn controls(s:&MediaStatus)->Vec<(&'static str,Control)> {
    let mut items=Vec::new();
    for (key,cmd) in [("musicPreview.play",Control::Play),("musicPreview.pause",Control::Pause),
        ("musicPreview.previous",Control::Previous),("musicPreview.next",Control::Next)] {
        if s.capabilities.permits(cmd){items.push((key,cmd));}
    }
    if let Some((lo,hi,pos))=player::seek_window(s) {
        // Clamp the UI target; the worker independently validates it.
        let back=pos.saturating_sub(15_000).max(lo);
        let forward=pos.saturating_add(15_000).min(hi);
        if back<pos {items.push(("musicPreview.back15",Control::SeekMs(back)));}
        if forward>pos {items.push(("musicPreview.forward15",Control::SeekMs(forward)));}
    }
    items
}
