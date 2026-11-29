use super::model::{Intent,Model};
use akula_music_wasapi_lab::external::{Control,MediaStatus,seek_ticks};
use masonry::{accesskit::Role,core::{NewWidget,PropertySet,WidgetId},kurbo::Size,layout::Length,
    properties::{Gap,Padding,types::CrossAxisAlignment},widgets::Flex};
use crate::i18n::t;
use crate::ui::{dialog::{CardSize,Modal,header},icons,scroll::ScrollArea,text::selectable,
    tokens::size,widgets::{IconButton,Label,Leading,TextButton,Variant}};

#[derive(Clone,Copy)]
pub(super) enum Action {Worker(Intent),OpenOfficial}

pub(super) struct Ids {
    pub(super) close:WidgetId,
    pub(super) actions:Vec<(WidgetId,Action)>,
}

pub(super) fn title()->String {t("musicPreview.title")}
fn card_size(room:Size)->Size {Size::new(room.width.min(640.0),room.height.min(550.0))}

pub(super) fn dialog(model:&Model)->(NewWidget<Modal>,Ids) {
    let (card,ids)=card(model);
    (Modal::new(card,&title(),CardSize::Window(card_size),Role::Dialog,false),ids)
}

pub(super) fn card(model:&Model)->(NewWidget<Flex>,Ids) {
    let close=NewWidget::new(IconButton::new(icons::X,t("musicPreview.close")));
    let mut ids=Ids{close:close.id(),actions:Vec::new()};
    let mut body=Flex::column().cross_axis_alignment(CrossAxisAlignment::Stretch)
        .with_fixed(label(&t("musicPreview.description")))
        .with_fixed(button(&t("musicPreview.openOfficial"),Action::OpenOfficial,&mut ids))
        .with_fixed(label(&t(model.notice.key())));
    if model.observation_used {
        let s=model.observation.summary();
        let seconds=s.progress_ms/1000;
        let labels=format!("{}{}",s.distinct_labels,if s.labels_truncated {"+"} else {""});
        body=body.with_fixed(label(&t("musicPreview.observationScope")))
            .with_fixed(label(&format!("{}: {:02}:{:02}:{:02}",t("musicPreview.observedTime"),seconds/3600,(seconds/60)%60,seconds%60)))
            .with_fixed(label(&format!("{}: {}",t("musicPreview.observedTracks"),labels)));
    }
    if model.pending.is_some() {
        body=body.with_fixed(label(&t("musicPreview.waiting")));
    }
    if model.idle() {
        body=body.with_fixed(button(&t("musicPreview.list"),Action::Worker(Intent::List),&mut ids));
    }
    if let Some(selected)=model.selected.as_ref() {
        let s=&selected.status;
        for (key,value) in [("musicPreview.track",&s.title),("musicPreview.artist",&s.artist),("musicPreview.album",&s.album),("musicPreview.source",&s.source)] {
            body=body.with_fixed(label(&format!("{}: {}",t(key),safe(value))));
        }
        body=body.with_fixed(label(&format!("{} · {}",t(playback_key(s.playback)),position(s.position_ticks))));
        if selected.approved && (model.observing || model.idle()) {
            let key=if model.observing {"musicPreview.stopObservation"} else {"musicPreview.startObservation"};
            body=body.with_fixed(button(&t(key),Action::Worker(Intent::Observe(selected.token,!model.observing)),&mut ids));
        }
        if model.idle() {
            body=body.with_fixed(button(&t("musicPreview.refresh"),Action::Worker(Intent::Status(selected.token)),&mut ids));
            if !selected.approved {
                body=body.with_fixed(label(&t("musicPreview.confirmHint")))
                    .with_fixed(button(&t("musicPreview.confirm"),Action::Worker(Intent::Confirm(selected.token)),&mut ids));
            } else {
                for (key,cmd) in controls(s) {
                    body=body.with_fixed(button(&t(key),Action::Worker(Intent::Control(selected.token,cmd)),&mut ids));
                }
            }
        }
    } else if model.idle() && let Some((listing,names))=&model.listing {
        if names.is_empty(){body=body.with_fixed(label(&t("musicPreview.empty")));}
        for (i,name) in names.iter().enumerate() {
            body=body.with_fixed(button(&format!("{}: {}",i+1,safe(name)),Action::Worker(Intent::Select(*listing,i)),&mut ids));
        }
    }
    let body=NewWidget::new(body).with_props(PropertySet::new()
        .with(Gap::new(Length::px(size::SPACE_8)))
        .with(Padding::all(Length::px(size::DIALOG_PADDING))));
    let card=Flex::column().cross_axis_alignment(CrossAxisAlignment::Stretch)
        .with_fixed(header(&title(),Some(close)))
        .with(NewWidget::new(ScrollArea::new(body)),1.0);
    (NewWidget::new(card),ids)
}
fn button(text:&str,action:Action,ids:&mut Ids)->NewWidget<TextButton> {
    let button=NewWidget::new(TextButton::new(text,Variant::Ghost));
    ids.actions.push((button.id(),action));
    button
}
fn label(text:&str)->NewWidget<Label> {
    selectable(text,|theme|theme.text_secondary,None,Leading::Px(size::SIZE_20 as f32))
}

pub(super) fn safe(text:&str)->String {
    text.chars().take(240).map(|c|if c.is_control() || matches!(c,'\u{202a}'..='\u{202e}'|'\u{2066}'..='\u{2069}'){' '}else{c}).collect()
}
fn playback_key(status:&str)->&'static str {
    match status {"playing"=>"musicPreview.playing","paused"=>"musicPreview.paused",
        "stopped"=>"musicPreview.stopped",_=>"musicPreview.unknown"}
}
fn position(ticks:i64)->String {
    let seconds=ticks.max(0)/10_000_000;
    format!("{:02}:{:02}",seconds/60,seconds%60)
}

pub(super) fn controls(s:&MediaStatus)->Vec<(&'static str,Control)> {
    let mut items=Vec::new();
    for (key,cmd) in [("musicPreview.play",Control::Play),("musicPreview.pause",Control::Pause),
        ("musicPreview.previous",Control::Previous),("musicPreview.next",Control::Next)] {
        if s.capabilities.permits(cmd){items.push((key,cmd));}
    }
    if s.capabilities.seek {
        for (key,delta) in [("musicPreview.back15",-150_000_000i64),("musicPreview.forward15",150_000_000)] {
            if let Some(ticks)=s.position_ticks.checked_add(delta).filter(|n|*n>=0) && let Ok(ms)=u64::try_from(ticks/10_000)
                && seek_ticks(ms,s.min_seek_ticks,s.max_seek_ticks).is_ok()
            {items.push((key,Control::SeekMs(ms)));}
        }
    }
    items
}
