use super::{Page,Action,label,safe,t,Flex};
use aquilum_core::music_catalog::Track;
use masonry::core::NewWidget;
pub(super) fn render(view:&mut Page,track:&Track,index:usize)->NewWidget<Flex>{
    let mut line=safe(&track.title);
    if let Some(artists)=&track.artists{
        for artist in artists.iter().take(4){line.push_str(" — ");line.push_str(&safe(&artist.name));}
    }
    if let Some(ms)=track.duration_ms{line.push_str(&format!("  {}:{:02}",ms/60_000,(ms/1000)%60));}
    if track.available==Some(false){line.push_str("  ");line.push_str(&t("musicNative.unavailable"));}
    let mut row=Flex::row().with(label(&line),1.0);
    if track.available!=Some(false)&&track.duration_ms.is_some_and(|ms|ms>0&&ms<=akula_music::direct_ipc::MAX_DURATION){
        row=row.with_fixed(view.button("musicNative.play",Action::Play(index),true));
    }
    NewWidget::new(row)
}
