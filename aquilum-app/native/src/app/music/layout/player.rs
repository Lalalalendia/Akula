use super::{Action,Ids,Intent,Model,button,label,playback_key,observation}; mod header;
use super::super::model::Selected; mod timing; pub(in super::super) use timing::time_label;
use akula_music::external::{MediaStatus,seek_ticks};
use crate::{i18n::t,ui::widgets::SeekBar};
use masonry::widgets::Flex;

mod transport; mod modes;
pub(in super::super) use {transport::transport,modes::mode_controls};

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
pub(super) fn section(mut body:Flex,model:&Model,selected:&Selected,ids:&mut Ids)->Flex {
    let s=&selected.status;
    body=body.with_fixed(header::metadata(s));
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
        }else{body=body.with_fixed(transport(selected,ids));if let Some(row)=mode_controls(selected,ids){body=body.with_fixed(row);}}
        body=body.with_fixed(button(&t("musicPreview.refresh"),Action::Worker(Intent::Status(selected.token)),ids));
        if super::super::background::can_mini(model) {
            body=body.with_fixed(button(&t("musicPreview.miniOpen"),Action::Mini,ids));
        }
    }
    body
}
