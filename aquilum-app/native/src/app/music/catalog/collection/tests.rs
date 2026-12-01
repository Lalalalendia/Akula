use super::*;
use super::super::super::layout;

pub(in super::super) fn contract() {
    protocol::contract();
    worker::contract();
    let _=Page::new(false);
    use super::super::super::model::{Model,Section};
    let (_,ids)=layout::card(&Model{section:Section::Catalog,..Model::default()});
    assert!(ids.actions.iter().any(|(_,a)|matches!(a,layout::Action::Collection)));
    let en:serde_json::Value=serde_json::from_str(include_str!(concat!(env!("CARGO_MANIFEST_DIR"),"/assets/locales/en.json"))).unwrap();
    let ru:serde_json::Value=serde_json::from_str(include_str!(concat!(env!("CARGO_MANIFEST_DIR"),"/assets/locales/ru.json"))).unwrap();
    assert_eq!(en["musicCollection"].as_object().unwrap().keys().collect::<Vec<_>>(),
        ru["musicCollection"].as_object().unwrap().keys().collect::<Vec<_>>());
    filters_and_refresh();
}

fn fixture()->Reply {
    protocol::decode(br#"{"kind":"scan","window":{"Id":1,"Hwnd":"2","Start":"3","Path":"C:/music.exe","Title":"Track","Signer":"CN=Yandex"},"controls":[{"Runtime":"42,1","Name":"Like","AutomationId":"a","Role":"ControlType.Button","Pattern":"Toggle","State":"Off"},{"Runtime":"42,2","Name":"Add to playlist","AutomationId":"b","Role":"ControlType.Button","Pattern":"Invoke","State":""},{"Runtime":"42,3","Name":"My Wave","AutomationId":"c","Role":"ControlType.Button","Pattern":"Invoke","State":""},{"Runtime":"42,4","Name":"Other action","AutomationId":"d","Role":"ControlType.Button","Pattern":"Invoke","State":""},{"Runtime":"42,5","Name":"Duplicate like","AutomationId":"e","Role":"ControlType.Button","Pattern":"Invoke","State":""},{"Runtime":"42,6","Name":"Duplicate like","AutomationId":"f","Role":"ControlType.Button","Pattern":"Invoke","State":""}]}"#).unwrap()
}

fn filters_and_refresh() {
    for name in ["Нравится","Убрать лайк","Dislike","Любимые треки"]{
        assert!(Category::Likes.includes(name));
    }
    assert!(Category::Playlists.includes("Добавить в плейлист"));
    assert!(Category::Wave.includes("Настройки Моей волны"));
    assert!(!Category::Likes.includes("Unlikeable"));
    assert!(!Category::Wave.includes("Sine waveform"));
    let (_,mut page)=Page::new(false);
    assert!(!page.complete(Ok(fixture())));
    for (category,expected) in [(Category::All,vec![0,1,2,3]),(Category::Likes,vec![0]),
        (Category::Playlists,vec![1]),(Category::Wave,vec![2])] {
        page.category=category;let _=page.build();
        let indices:Vec<_>=page.actions.iter().filter_map(|(_,a)|match a{Action::Choose(i)=>Some(*i),_=>None}).collect();
        assert_eq!(indices,expected);
    }
    page.choice=Some(2);let _=page.build();
    assert!(page.actions.iter().any(|(_,a)|matches!(a,Action::Confirm)));
    assert!(!page.actions.iter().any(|(_,a)|matches!(a,Action::Choose(_))));
    // Only successful explicit send schedules one read. Refresh never mutates.
    page.snapshot=None;page.choice=None;page.sending=true;
    assert!(page.complete(Ok(Reply::Sent)));
    assert!(page.last_sent);assert!(!page.sending);
    assert!(!page.complete(Ok(fixture())));
    assert!(page.last_sent);assert_eq!(page.category,Category::Wave);
    assert!(!page.complete(Err(())));assert!(page.last_sent);
    page.last_sent=false;page.sending=true;
    assert!(!page.complete(Ok(Reply::Error{code:"stale".into()})));
    assert!(!page.last_sent);assert!(!page.sending);
    page.sending=true;assert!(!page.complete(Err(())));assert!(!page.last_sent);
    assert!(!page.complete(Ok(Reply::Sent))); // unsolicited ack never schedules another job
}
