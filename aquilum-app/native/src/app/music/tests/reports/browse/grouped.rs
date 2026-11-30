use super::*;

fn groups(c:&Controller)->&akula_music_storage::external::report::history::groups::GroupPage {
    assert_eq!(c.model.browser.phase,BrowsePhase::Ready);
    assert!(c.model.browser.grouped);
    assert!(c.model.browser.page.is_none());
    c.model.browser.groups.as_deref().unwrap()
}

#[test]
fn grouped_browser_preserves_pagination_filters_and_raw_mode() {
    let _serial=SERIAL.lock().unwrap_or_else(|e|e.into_inner());
    let dir=tempfile::tempdir().unwrap();
    let mut db=ExternalHistory::open(&dir.path().join("external-history.sqlite3")).unwrap();
    let id=db.begin("local").unwrap();
    for seq in 1..=54 {
        let title=if ((seq-1)/2)%2==0 {"Alpha"}else{"Beta"};
        db.append("local",id,row(seq,seq*5000,title)).unwrap();
    }
    drop(db);
    let mut c=start(Arc::new(Witness::default()),None).with_history_directory(dir.path().to_path_buf());
    assert!(act(&mut c,Browse::Open));settle(&mut c);
    assert_eq!(page(&c).entries.len(),25);
    assert!(visible(&c,Browse::Grouped(true)));
    assert!(act(&mut c,Browse::Grouped(true)));settle(&mut c);
    assert_eq!(groups(&c).entries.len(),25);
    let g=&groups(&c).entries[0];assert_eq!((g.first.seq,g.last.seq,g.observations,g.estimated_ms),(53,54,2,9800));
    assert!(act(&mut c,Browse::Next));settle(&mut c);
    assert_eq!(groups(&c).entries.len(),2);
    assert!(act(&mut c,Browse::Previous));settle(&mut c);
    assert_eq!(groups(&c).entries[0].last.seq,54);
    assert!(c.edit_history_search("alpha"));assert!(!act(&mut c,Browse::Next));
    assert!(act(&mut c,Browse::Search));settle(&mut c);
    assert_eq!(groups(&c).entries.len(),14);
    assert!(groups(&c).entries.iter().all(|g|g.title=="Alpha" && g.observations==2));
    assert!(act(&mut c,Browse::Grouped(false)));settle(&mut c);
    assert_eq!(page(&c).entries.len(),25);assert!(c.model.browser.groups.is_none());
    assert!(page(&c).entries.iter().all(|r|r.title=="Alpha"));
    assert!(act(&mut c,Browse::Back));settle(&mut c);
    drop(c);release_reader(dir.path());
}

#[test]
fn grouped_mode_exports_all_underlying_receipts_without_switching_view() {
    use super::super::super::super::browse::ExportState;
    let _serial=SERIAL.lock().unwrap_or_else(|e|e.into_inner());
    let dir=tempfile::tempdir().unwrap();
    let mut db=ExternalHistory::open(&dir.path().join("external-history.sqlite3")).unwrap();
    let id=db.begin("local").unwrap();
    for seq in 1..=51 {db.append("local",id,row(seq,seq*5000,"track")).unwrap();}
    db.append("local",id,row(52,260000,"other")).unwrap();drop(db);
    let mut c=start(Arc::new(Witness::default()),None).with_history_directory(dir.path().to_path_buf());
    assert!(act(&mut c,Browse::Open));settle(&mut c);
    assert!(act(&mut c,Browse::Grouped(true)));settle(&mut c);
    assert!(c.edit_history_search("track"));assert!(act(&mut c,Browse::Search));settle(&mut c);
    assert_eq!(groups(&c).entries.len(),1);
    let destination=dir.path().join("history.json");
    assert!(c.export_history(Format::Json,destination.clone(),Instant::now()));
    assert!(!act(&mut c,Browse::Grouped(false)));
    let end=Instant::now()+Duration::from_secs(8);
    while c.model.browser.export.busy() {
        assert!(Instant::now()<end,"grouped export timeout");
        c.poll(Instant::now());thread::sleep(Duration::from_millis(2));
    }
    assert_eq!(c.model.browser.export,ExportState::Done(51));
    let json:serde_json::Value=serde_json::from_slice(&std::fs::read(destination).unwrap()).unwrap();
    let rows=json["observations"].as_array().unwrap();
    assert_eq!(rows.len(),51);assert!(rows.iter().all(|r|r["title"]=="track"));
    assert_eq!(groups(&c).entries[0].observations,51);
    assert!(act(&mut c,Browse::Back));settle(&mut c);
    drop(c);release_reader(dir.path());
}
