//! User-initiated browser navigation, not a provider API or account session.
use super::{layout,model::Model};
mod view;
pub(super) use view::View;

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
    if !model.idle(){return None;}
    let s=model.selected.as_ref().filter(|s|s.approved)?;
    let title=layout::safe(&s.status.title);
    if title.trim().is_empty(){return None;}
    let q=format!("{} {}",layout::safe(&s.status.artist),title);
    valid(&q).map(str::to_owned)
}

#[cfg(test)] pub(super) fn contract() {
    assert_eq!(search_url("  A B & #?%  ").unwrap(),format!("{PREFIX}A%20B%20%26%20%23%3F%25"));
    assert_eq!(search_url("Шок").unwrap(),format!("{PREFIX}%D0%A8%D0%BE%D0%BA"));
    assert_eq!(search_url("https://evil.example/?x=1").unwrap(),format!("{PREFIX}https%3A%2F%2Fevil.example%2F%3Fx%3D1"));
    for q in ["","  ","a\n","a\0","a\u{202e}"] {assert!(search_url(q).is_none());}
    assert!(search_url(&"а".repeat(128)).is_some());
    assert!(search_url(&"а".repeat(129)).is_none());
    assert!(current_query(&Model::default()).is_none());
    let en:serde_json::Value=serde_json::from_str(include_str!("../../../assets/locales/en.json")).unwrap();
    let ru:serde_json::Value=serde_json::from_str(include_str!("../../../assets/locales/ru.json")).unwrap();
    let en=en["musicCatalog"].as_object().unwrap();let ru=ru["musicCatalog"].as_object().unwrap();
    assert_eq!(en.len(),8);assert_eq!(en.keys().collect::<Vec<_>>(),ru.keys().collect::<Vec<_>>());
}
