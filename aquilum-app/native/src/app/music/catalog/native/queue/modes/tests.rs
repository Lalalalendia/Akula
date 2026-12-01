use super::*;
use aquilum_core::music_catalog::parse_search;
fn fixture()->Queue{
    let rows=parse_search(br#"{"result":{"tracks":{"results":[
        {"id":1,"title":"One","durationMs":1000},{"id":2,"title":"Two","durationMs":1000},
        {"id":3,"title":"Three","durationMs":1000},{"id":4,"title":"Four","durationMs":1000}
    ]}}}"#).unwrap().tracks.unwrap().rows;
    Queue::from_results(&rows,0).unwrap()
}
#[test]
fn repeat_one_affects_natural_end_but_not_manual_next(){
    let mut q=fixture();q.cycle_repeat();
    assert_eq!(q.repeat(),Repeat::One);
    assert_eq!(q.next_id().as_deref(),Some("1"));
    assert_eq!(q.natural_end().unwrap().id,"1");
    assert_eq!(q.next().unwrap().id,"2");
    q.cycle_repeat();
    assert_eq!(q.repeat(),Repeat::All);
    q.next().unwrap();q.next().unwrap();
    assert_eq!(q.next_id().as_deref(),Some("1"));
    assert_eq!(q.natural_end().unwrap().id,"1");
    assert_eq!(q.previous().unwrap().id,"4");
    q.cycle_repeat();assert_eq!(q.repeat(),Repeat::Off);
    assert!(q.next_id().is_none());assert!(q.natural_end().is_none());
}
#[test]
fn shuffle_preserves_current_and_restores_unplayed_order(){
    let mut q=fixture();
    let mut k=4;
    q.set_shuffle(true,||{k-=1;k});
    assert!(q.shuffled());
    assert_eq!(q.current().unwrap().id,"1");
    assert_eq!(q.upcoming().collect::<Vec<_>>(),vec!["Four","Three","Two"]);
    assert_eq!(q.next().unwrap().id,"4");
    q.set_shuffle(false,||panic!("restoring order needs no randomness"));
    assert_eq!(q.current().unwrap().id,"4");
    assert_eq!(q.upcoming().collect::<Vec<_>>(),vec!["Two","Three"]);
    assert_eq!(q.previous().unwrap().id,"1");
}
