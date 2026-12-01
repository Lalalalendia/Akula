use aquilum_core::music_catalog::SearchResults;
use super::super::super::layout::{label,safe};
use crate::i18n::t;
use masonry::widgets::Flex;

const MAX_VISIBLE:usize=25;
pub(super) fn append(mut body:Flex,result:&SearchResults)->Flex{
    let mut count=0;
    if let Some(page)=&result.tracks{
        if !page.rows.is_empty(){body=body.with_fixed(label(&t("musicNative.tracks")));}
        for track in page.rows.iter().take(MAX_VISIBLE){
            let mut line=safe(&track.title);
            if let Some(artists)=&track.artists{
                for artist in artists.iter().take(4){line.push_str(" — ");line.push_str(&safe(&artist.name));}
            }
            if let Some(ms)=track.duration_ms{line.push_str(&format!("  {}:{:02}",ms/60_000,(ms/1000)%60));}
            if track.available==Some(false){line.push_str("  ");line.push_str(&t("musicNative.unavailable"));}
            body=body.with_fixed(label(&line));count+=1;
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
