use super::{Action,Ids,Intent,Model,button,label,safe,controls,playback_key,observation};
use super::super::model::Selected; mod timing; pub(in super::super) use timing::time_label;
use akula_music::external::{Control,MediaStatus,seek_ticks};
use crate::{i18n::t,ui::{icons::{Icon,Shape},widgets::{IconButton,SeekBar}}};
use masonry::{core::NewWidget,widgets::Flex};

const PLAY:Icon=Icon::lucide(&[Shape::Path("m9 5 11 7-11 7Z")]);
const PAUSE:Icon=Icon::lucide(&[Shape::Rect{x:7.0,y:5.0,w:3.0,h:14.0,rx:1.0},Shape::Rect{x:14.0,y:5.0,w:3.0,h:14.0,rx:1.0}]);
const PREVIOUS:Icon=Icon::lucide(&[Shape::Path("M5 5v14m14-14-11 7 11 7Z")]);
const NEXT:Icon=Icon::lucide(&[Shape::Path("M19 5v14M5 5l11 7-11 7Z")]);
const BACK:Icon=Icon::lucide(&[Shape::Path("M11 5 3 12l8 7Zm10 0-8 7 8 7Z")]);
const FORWARD:Icon=Icon::lucide(&[Shape::Path("m3 5 8 7-8 7Zm10 0 8 7-8 7Z")]);

/// Seekable window, not necessarily the actual start/end of a track.
/// Round bounds inward to whole milliseconds; do not invent duration.
pub(in super::super) fn seek_window(s:&MediaStatus)->Option<(u64,u64,u64)> {
    if !s.capabilities.seek || s.min_seek_ticks<0 || s.max_seek_ticks<=s.min_seek_ticks
        || !(s.min_seek_ticks..=s.max_seek_ticks).contains(&s.position_ticks) {return None;}
    let lo=u64::try_from(s.min_seek_ticks/10_000+i64::from(s.min_seek_ticks%10_000!=0)).ok()?;
    let hi=u64::try_from(s.max_seek_ticks/10_000).ok()?;
    if hi<=lo {return None;}
    seek_ticks(lo,s.min_seek_ticks,s.max_seek_ticks).ok()?;
    seek_ticks(hi,s.min_seek_ticks,s.max_seek_ticks).ok()?;
    let pos=u64::try_from(s.position_ticks/10_000).ok()?.clamp(lo,hi);
    Some((lo,hi,pos))
}
fn transport(s:&Selected,ids:&mut Ids)->NewWidget<Flex> {
    let offered=controls(&s.status);
    let mut row=Flex::row();
    for (key,icon) in [("musicPreview.previous",PREVIOUS),("musicPreview.back15",BACK),
        ("musicPreview.play",PLAY),("musicPreview.pause",PAUSE),
        ("musicPreview.forward15",FORWARD),("musicPreview.next",NEXT)] {
        if let Some((_,cmd))=offered.iter().find(|(k,_)|*k==key) {
            let both=s.status.capabilities.play && s.status.capabilities.pause;
            if both && ((*cmd==Control::Play && s.status.playback=="playing")
                || (*cmd==Control::Pause && matches!(s.status.playback,"paused"|"stopped"))) {continue;}
            let widget=NewWidget::new(IconButton::new(icon,t(key)));
            ids.actions.push((widget.id(),Action::Worker(Intent::Control(s.token,*cmd))));
            row=row.with_fixed(widget);
        }
    }
    NewWidget::new(row)
}
pub(super) fn section(mut body:Flex,model:&Model,selected:&Selected,ids:&mut Ids)->Flex {
    let s=&selected.status;
    for (key,value) in [("musicPreview.track",&s.title),("musicPreview.artist",&s.artist),
        ("musicPreview.album",&s.album),("musicPreview.source",&s.source)] {
        body=body.with_fixed(label(&format!("{}: {}",t(key),safe(value))));
    }
    body=body.with_fixed(label(&format!("{} · {}",t(playback_key(s.playback)),time_label(s))));
    if let Some((lo,hi,pos))=seek_window(s) {
        let title=t("musicPreview.seekRange");
        let text=format!("{title}: {} – {}",observation::position((lo*10_000) as i64),observation::position((hi*10_000) as i64));
        let enabled=model.idle() && selected.approved;
        let bar=SeekBar::new(&title,lo,hi,pos,enabled);
        if enabled {ids.seek=Some((bar.id(),selected.token));}
        body=body.with_fixed(label(&text)).with_fixed(bar);
    }
    if model.idle() {
        if !selected.approved {
            body=body.with_fixed(label(&t("musicPreview.confirmHint")))
                .with_fixed(button(&t("musicPreview.confirm"),Action::Worker(Intent::Confirm(selected.token)),ids));
        }else{body=body.with_fixed(transport(selected,ids));}
        body=body.with_fixed(button(&t("musicPreview.refresh"),Action::Worker(Intent::Status(selected.token)),ids));
    }
    body
}
