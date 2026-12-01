use aquilum_core::music_catalog::SearchResults;
use super::{Page,Action};
use super::super::super::layout::{label,safe};
use crate::i18n::t;
use masonry::widgets::Flex;

mod track;
use super::queue::MAX_VISIBLE;
pub(super) fn append(view:&mut Page,mut body:Flex,result:&SearchResults)->Flex{
    let mut count=0;
    if let Some(page)=&result.tracks{
        if !page.rows.is_empty(){body=body.with_fixed(label(&t("musicNative.tracks")));}
        for (index,track) in page.rows.iter().take(MAX_VISIBLE).enumerate(){
            body=body.with_fixed(track::render(view,track,index));count+=1;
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
