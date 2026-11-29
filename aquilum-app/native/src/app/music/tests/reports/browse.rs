undefined

#[test]
fn export_uses_applied_filter_not_current_page_and_refuses_duplicate_job() {
    use super::super::super::browse::ExportState;
    use akula_music_storage::external::report::history::export::Format;
    let _serial=SERIAL.lock().unwrap_or_else(|e|e.into_inner());
    let dir=tempfile::tempdir().unwrap();
    let mut db=ExternalHistory::open(&dir.path().join("external-history.sqlite3")).unwrap();
    let id=db.begin("local").unwrap();
    for seq in 1..=53 {db.append("local",id,row(seq,seq*1000,"track")).unwrap();}
    db.append("local",id,row(54,54000,"other")).unwrap();drop(db);
    let mut c=start(Arc::new(Witness::default()),None).with_history_directory(dir.path().to_path_buf());
    assert!(act(&mut c,Browse::Open));settle(&mut c);
    assert!(c.edit_history_search("track"));
    let destination=dir.path().join("history.json");
    assert!(!c.export_history(Format::Json,destination.clone(),Instant::now()));
    assert!(act(&mut c,Browse::Search));settle(&mut c);
    assert!(act(&mut c,Browse::Next));settle(&mut c);
    assert_eq!(page(&c).entries.len(),25);
    assert!(c.export_history(Format::Json,destination.clone(),Instant::now()));
    assert!(!c.export_history(Format::Json,dir.path().join("duplicate.json"),Instant::now()));
    assert!(!act(&mut c,Browse::Back));
    assert!(!c.edit_history_search("other"));
    let end=Instant::now()+Duration::from_secs(8);
    while c.model.browser.export.busy() {
        assert!(Instant::now()<end,"history export timeout");
        c.poll(Instant::now());thread::sleep(Duration::from_millis(2));
    }
    assert_eq!(c.model.browser.export,ExportState::Done(53));
    let json:serde_json::Value=serde_json::from_slice(&std::fs::read(destination).unwrap()).unwrap();
    let rows=json["observations"].as_array().unwrap();
    assert_eq!(rows.len(),53);assert!(rows.iter().all(|r|r["title"]=="track"));
    assert_eq!(page(&c).entries[0].key.seq,28);
    assert!(act(&mut c,Browse::Back));settle(&mut c);
    drop(c);release_reader(dir.path());
}
