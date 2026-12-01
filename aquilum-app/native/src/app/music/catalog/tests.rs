use super::*;

pub(in super::super) fn contract() {
    assert_eq!(search_url("  A B & #?%  ").unwrap(),format!("{PREFIX}A%20B%20%26%20%23%3F%25"));
    assert_eq!(search_url("Шок").unwrap(),format!("{PREFIX}%D0%A8%D0%BE%D0%BA"));
    assert_eq!(search_url("https://evil.example/?x=1").unwrap(),format!("{PREFIX}https%3A%2F%2Fevil.example%2F%3Fx%3D1"));
    for q in ["","  ","a\n","a\0","a\u{202e}"] {assert!(search_url(q).is_none());}
    assert!(search_url(&"а".repeat(128)).is_some());
    assert!(search_url(&"а".repeat(129)).is_none());
    assert!(current_query(&Model::default()).is_none());
    links::contract();
    super::collection::contract();
    assert_eq!(Mode::Link.target("https://music.yandex.ru/track/1?utm_source=web").as_deref(),Some("https://music.yandex.ru/track/1"));
    assert!(Mode::Link.target("Queen").is_none());
    assert_eq!(Mode::Search.target("Queen"),search_url("Queen"));
    let (_,ids)=layout::card(&Model{section:super::super::model::Section::Catalog,..Model::default()});
    assert!(ids.actions.iter().any(|(_,a)|matches!(a,layout::Action::Catalog(Mode::Link))));
    let _=View::card(Mode::Link,"");
    let en:serde_json::Value=serde_json::from_str(include_str!("../../../../assets/locales/en.json")).unwrap();
    let ru:serde_json::Value=serde_json::from_str(include_str!("../../../../assets/locales/ru.json")).unwrap();
    let en=en["musicCatalog"].as_object().unwrap();let ru=ru["musicCatalog"].as_object().unwrap();
    assert_eq!(en.len(),14);assert_eq!(en.keys().collect::<Vec<_>>(),ru.keys().collect::<Vec<_>>());
}
