//! Keep the mounted player for read-only position updates. Any identity,
//! mode, capability, bounds or other structural change requires rebuilding.
use super::{Action,Ids,Intent,Model,label,controls,playback_key,player};
use super::super::model::Section;
use akula_music::{external::{MediaStatus,Control,worker::{Token,Operation}},volume::{Status,channel::Row}};
use crate::{i18n::t,ui::widgets::Label};
use masonry::core::{NewWidget,WidgetId};
mod patch;

#[derive(PartialEq,Eq)]
struct Frame {
    token:Token,
    media:MediaStatus,
    range:Option<(u64,u64)>,
    keys:Vec<&'static str>,
    notice:super::super::model::Notice,
    history:super::super::history::View,
    mixer:Option<(Token,Row,Status,bool)>,
    mixer_listing:Option<(Token,Vec<Row>)>,
    mixer_failed:bool,
}
impl Frame {
    fn read(model:&Model)->Option<Self>{
        if !model.ready || model.section!=Section::Player || model.observing ||
            model.history.busy() || model.browser.active() || model.maintenance.locked(){return None;}
        let s=model.selected.as_ref().filter(|s|s.approved)?;
        if model.pending.is_some_and(|(_,op)|op!=(Operation::Status{selection:s.token})){return None;}
        let mut media=s.status.clone();media.position_ticks=0;
        Some(Self{
            token:s.token,media,
            range:player::seek_window(&s.status).map(|(lo,hi,_)|(lo,hi)),
            keys:controls(&s.status).into_iter().map(|(key,_)|key).collect(),
            notice:model.notice,history:model.history,
            mixer:model.mixer.selected.as_ref().map(|s|(s.token,s.row.clone(),s.status,s.approved)),
            mixer_listing:model.mixer.listing.clone(),mixer_failed:model.mixer.failed,
        })
    }
}
pub(in super::super) struct View {
    frame:Frame,
    label:WidgetId,
    compact:bool,
    busy:bool,
}

fn caption(s:&MediaStatus,compact:bool,busy:bool)->String {
    let time=player::time_label(s);
    let mut value=if compact{time}else{format!("{} · {time}",t(playback_key(s.playback)))};
    if busy{value.push_str(&format!(" · {}",t("musicPreview.waiting")));}
    value
}
pub(in super::super) fn time(model:&Model,ids:&mut Ids,compact:bool,s:&MediaStatus)->NewWidget<Label>{
    let widget=label(&caption(s,compact,false));
    if model.idle(){
        ids.pulse=Frame::read(model).map(|frame|View{frame,label:widget.id(),compact,busy:false});
    }
    widget
}

fn relative(s:&MediaStatus)->Vec<Control>{
    controls(s).into_iter().filter_map(|(_,c)|matches!(c,Control::SeekMs(_)).then_some(c)).collect()
}
fn blocked(a:Action)->bool{
    matches!(a,Action::Worker(intent) if !matches!(intent,Intent::Show(_))) ||
        matches!(a,Action::Mini|Action::Background)
}
