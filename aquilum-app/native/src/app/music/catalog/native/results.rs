use aquilum_core::music_catalog::SearchResults;
use super::{Page,Action};
use super::super::super::layout::{label,safe};
use crate::i18n::t;
use masonry::widgets::Flex;

const MAX_VISIBLE:usize=25;
pub(super) fn append(view:&mut Page,mut body:Flex,result:&SearchResults)->Flex{
    let mut count=0;
    if let Some(page)=&result.tracks{
        if !page.rows.is_empty(){body=body.with_fixed(label(&t("musicNative.tracks")));}
        for (index,track) in page.rows.iter().take(MAX_VISIBLE).enumerate(){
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
            body=body.with_fixed(masonry::core::NewWidget::new(row));count+=1;
        }
    }
    if let Some(page)=&result.artists{
        if !page.rows.is_empty(){body=body.with_fixed(label(&t("musicNative.artists")));}
        for item in page.rows.iter().take(MAX_VISIBLE){body=body.with_fixed(label(&safe(&item.identity.name)));count+=1;}
    }
    if let Some(page)=&result.albums{
        if !page.rows.is_empty(){body=body.with_fixed(label(&t("musicNative.albums")));}
        for item in page.rows.iter().take(MAX_VISIBLE){body=body.with_fixed(label(&safe(&item.identity.name)));count+=1;}
    }
    if let Some(page)=&result.playlists{
        if !page.rows.is_empty(){body=body.with_fixed(label(&t("musicNative.playlists")));}
        for item in page.rows.iter().take(MAX_VISIBLE){body=body.with_fixed(label(&safe(&item.title)));count+=1;}
    }
    if count==0{body=body.with_fixed(label(&t("musicNative.empty")));}
    body
}
