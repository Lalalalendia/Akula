use super::*;
use aquilum_core::music_catalog::parse_search;
fn rows()->Vec<CatalogTrack>{
    parse_search(br#"{"result":{"tracks":{"results":[
        {"id":1,"title":"Before","durationMs":1000},
        {"id":2,"title":"Selected","durationMs":1000},
        {"id":3,"title":"Unavailable","available":false,"durationMs":1000},
        {"id":2,"title":"Duplicate","durationMs":1000},
        {"id":4,"title":"Unknown duration"},
        {"id":5,"title":"Next","durationMs":2000}
    ]}}}"#).unwrap().tracks.unwrap().rows
}
#[test]
fn chosen_track_and_visible_order_reuse_queue_reducer(){
    let mut q=Queue::from_results(&rows(),1).unwrap();
    assert_eq!(q.current().unwrap().id,"2");
    assert!(!q.has_previous());
    assert_eq!(q.upcoming().collect::<Vec<_>>(),vec!["Next"]);
    assert_eq!(q.next().unwrap().id,"5");assert!(q.has_previous());assert!(!q.has_next());
    assert_eq!(q.previous().unwrap().id,"2");
    assert_eq!(q.next().unwrap().id,"5");
    assert!(q.next().is_none());assert!(q.current().is_none());
}
#[test]
fn invalid_selection_and_hidden_rows_do_not_enter_queue(){
    let mut rows=rows();
    assert!(Queue::from_results(&rows,2).is_none());
    assert!(Queue::from_results(&rows,4).is_none());
    while rows.len()<=MAX_VISIBLE{
        let mut track=rows[0].clone();track.id=(rows.len()+100).to_string();rows.push(track);
    }
    let mut q=Queue::from_results(&rows,MAX_VISIBLE-1).unwrap();
    assert!(!q.has_next());assert!(q.next().is_none());
    assert!(Queue::from_results(&rows,MAX_VISIBLE).is_none());
}
#[test]
fn pending_stop_cannot_be_overwritten_by_navigation(){
    let stop=Pending::Audio(Command::Stop);
    assert_eq!(Pending::merge(Some(stop),Pending::Next),stop);
    assert_eq!(Pending::merge(Some(Pending::Previous),stop),stop);
    assert_eq!(Pending::merge(Some(Pending::Next),Pending::Previous),Pending::Previous);
}

#[test]
fn automatic_advance_requires_joined_natural_end_and_honors_stop(){
    let end=Status{phase:Phase::Ended,accepted:true,pending:false,joined:true,position_ms:1000,listened_ms:1000};
    assert_eq!(Pending::after_join(end,None,false),Some(Pending::Next));
    assert_eq!(Pending::after_join(end,None,true),None);
    assert_eq!(Pending::after_join(end,Some(Pending::Next),false),Some(Pending::Next));
    assert_eq!(Pending::after_join(end,Some(Pending::Previous),false),Some(Pending::Previous));
    assert_eq!(Pending::after_join(end,Some(Pending::Audio(Command::Stop)),false),None);
    assert_eq!(Pending::after_join(Status{joined:false,..end},None,false),None);
    for phase in [Phase::Failed,Phase::Stopped,Phase::Playing,Phase::Paused,Phase::Loading]{
        assert_eq!(Pending::after_join(Status{phase,..end},None,false),None);
    }
}
