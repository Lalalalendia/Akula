//! User-initiated browser navigation, not a provider API or account session.
use super::{layout,model::Model};
mod view; mod links; mod mode; mod collection; mod navigation; mod native;
pub(super) use mode::Mode;
pub(super) use navigation::View;

const PREFIX:&str="https://music.yandex.ru/search?text=";
const MAX_QUERY:usize=256;

pub(super) fn valid(query:&str)->Option<&str> {
    let q=query.trim();
    (!q.is_empty() && query.len()<=MAX_QUERY && !query.chars().any(|c|c.is_control() ||
        matches!(c,'\u{202a}'..='\u{202e}'|'\u{2066}'..='\u{2069}'))).then_some(q)
}

pub(super) fn search_url(query:&str)->Option<String> {
    let q=valid(query)?;
    const HEX:&[u8;16]=b"0123456789ABCDEF";
    let mut url=String::with_capacity(PREFIX.len()+q.len()*3);
    url.push_str(PREFIX);
    for b in q.bytes() {
        if b.is_ascii_alphanumeric() || matches!(b,b'-'|b'_'|b'.'|b'~') {
            url.push(char::from(b));
        }else{
            url.push('%');url.push(char::from(HEX[usize::from(b>>4)]));
            url.push(char::from(HEX[usize::from(b&15)]));
        }
    }
    Some(url)
}

pub(super) fn current_query(model:&Model)->Option<String> {
    if !model.ready || model.pending.is_some_and(|(_,op)|!matches!(op,akula_music::external::worker::Operation::Status{..})){return None;}
    let s=model.selected.as_ref().filter(|s|s.approved)?;
    let title=layout::safe(&s.status.title);
    if title.trim().is_empty(){return None;}
    let q=format!("{} {}",layout::safe(&s.status.artist),title);
    valid(&q).map(str::to_owned)
}

#[cfg(test)] mod tests;
#[cfg(test)] pub(super) use tests::contract;
