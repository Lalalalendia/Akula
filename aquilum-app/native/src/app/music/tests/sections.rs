use super::*;
use super::super::{model::Section,reports::Request as Report,browse::Request as Browse};

fn offered(c:&Controller,intent:Intent)->bool {
    layout::card(&c.model).1.actions.iter().any(|(_,action)|
        matches!(action,Action::Worker(value) if *value==intent))
}
pub(super) fn contract() {
    let dir=tempfile::tempdir().unwrap();
    let w=Arc::new(Witness::default());
    let mut c=start(w.clone(),None).with_history_directory(dir.path().to_path_buf());
    assert_eq!(c.model.section,Section::Player);
    for section in [Section::Player,Section::Catalog,Section::History] {
        assert!(offered(&c,Intent::Show(section)));
    }
    assert!(offered(&c,Intent::List));
    assert!(!offered(&c,Intent::Report(Report::Refresh)));
    assert!(!layout::card(&c.model).1.actions.iter().any(|(_,a)|matches!(a,Action::Collection)));
    let token=approve(&mut c,0);
    let status_count=w.statuses.load(Ordering::Acquire);
    assert!(c.action(Intent::Show(Section::Catalog),Instant::now()));
    assert!(layout::card(&c.model).1.actions.iter().any(|(_,a)|matches!(a,Action::Collection)));
    assert!(controls_in_card(&c).is_empty());
    assert!(!offered(&c,Intent::Report(Report::Refresh)));
    assert!(c.action(Intent::Show(Section::History),Instant::now()));
    assert!(offered(&c,Intent::Report(Report::Refresh)));
    assert!(offered(&c,Intent::Browse(Browse::Open)));
    assert!(!offered(&c,Intent::List));
    assert!(controls_in_card(&c).is_empty());
    assert!(!c.action(Intent::Show(Section::History),Instant::now()));
    assert!(c.action(Intent::Show(Section::Player),Instant::now()));
    assert_eq!(c.model.selected.as_ref().unwrap().token,token);
    assert!(c.model.selected.as_ref().unwrap().approved);
    assert_eq!(w.statuses.load(Ordering::Acquire),status_count);
    assert_eq!(w.controls.load(Ordering::Acquire),0);
    assert!(offered(&c,Intent::Control(token,Control::Next)));
    assert!(c.action(Intent::Control(token,Control::Next),Instant::now()));
    assert!(c.action(Intent::Show(Section::History),Instant::now()));
    wait(&mut c);
    assert_eq!(c.model.section,Section::History);
    assert_eq!(w.controls.load(Ordering::Acquire),1);
    assert_eq!(c.model.selected.as_ref().unwrap().token,token);
    assert!(c.action(Intent::Show(Section::Player),Instant::now()));
    assert!(c.action(Intent::Observe(token,true),Instant::now()));drain_request(&mut c);
    assert!(c.action(Intent::Show(Section::History),Instant::now()));
    assert!(c.model.observing);
    assert!(offered(&c,Intent::Observe(token,false)));
    assert!(!offered(&c,Intent::Browse(Browse::Open)));
    assert!(c.action(Intent::Observe(token,false),Instant::now()));
    assert!(!c.model.observing);
    let mut model=super::super::model::Model::default();
    assert!(model.show(Section::Catalog));
    model.fail(Notice::Unavailable);
    assert_eq!(model.section,Section::Catalog);
    refresh::contract();
}

#[path="sections/refresh.rs"] mod refresh;
