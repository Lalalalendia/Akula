use akula_music_storage::{Store,StoreError,external::{ExternalHistory,Observation,report::{ReportError,
    history::{Field,Filter,export::{Format,write_history}}}}};
use std::{fs,io::{self,Write},path::PathBuf,sync::atomic::{AtomicU64,Ordering},time::{SystemTime,UNIX_EPOCH}};

static NEXT:AtomicU64=AtomicU64::new(0);
struct Fixture(PathBuf);
impl Fixture {
    fn new()->Self {
        let n=SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos();
        let dir=std::env::temp_dir().join(format!("akula-export-{}-{n}-{}",std::process::id(),NEXT.fetch_add(1,Ordering::Relaxed)));
        fs::create_dir(&dir).unwrap();Self(dir)
    }
    fn open(&self)->ExternalHistory {ExternalHistory::open(&self.0.join("external-history.sqlite3")).unwrap()}
}
impl Drop for Fixture {fn drop(&mut self){let _=fs::remove_dir_all(&self.0);}}
fn filter()->Filter {Filter{lo_ms:10,hi_ms:1000,source:None,field:Field::Any,search:String::new()}}
fn receipt(seq:i64,at:i64,title:&str)->Observation<'_> {
    Observation{seq,observed_at_ms:at,estimated_ms:4900,source:"player",title,artist:"artist",album:"album"}
}

#[test]
fn export_all_matching_rows_across_page_boundaries() {
    let f=Fixture::new();let mut db=f.open();
    let a=db.begin("local").unwrap();let b=db.begin("other").unwrap();
    for seq in 1..=230 {db.append("local",a,receipt(seq,seq+10,"match")).unwrap();}
    db.append("local",a,receipt(231,241,"excluded")).unwrap();
    db.append("local",a,receipt(232,1000,"match")).unwrap();
    db.append("other",b,receipt(1,50,"match")).unwrap();
    let mut buf=Vec::new();
    let exported=write_history(&f.0,"local",Filter{search:"MATCH".into(),..filter()},Format::Json,&mut buf).unwrap();
    assert!(exported.exists);assert_eq!(exported.rows,230);
    let s=String::from_utf8(buf).unwrap();
    assert_eq!(s.matches("\"title\":\"match\"").count(),230);
    assert!(!s.contains("excluded"));
    assert!(s.find("\"seq\":230,").unwrap()<s.find("\"seq\":1,").unwrap());
    assert!(s.ends_with("]}\n"));
}

#[test]
fn csv_escapes_text_and_json_retains_original_unicode() {
    let f=Fixture::new();let mut db=f.open();let a=db.begin("local").unwrap();
    db.append("local",a,receipt(1,20,"=1+1")).unwrap();
    db.append("local",a,receipt(2,30,"Музыка, \"да\"\nстрока\\")).unwrap();
    let mut csv=Vec::new();
    assert_eq!(write_history(&f.0,"local",filter(),Format::Csv,&mut csv).unwrap().rows,2);
    let csv=String::from_utf8(csv).unwrap();
    assert!(csv.starts_with("\u{feff}observed_at_ms,"));
    assert!(csv.contains("\"'=1+1\""));
    assert!(csv.contains("\"Музыка, \"\"да\"\"\nстрока\\\""));
    let mut json=Vec::new();
    write_history(&f.0,"local",filter(),Format::Json,&mut json).unwrap();
    let json=String::from_utf8(json).unwrap();
    assert!(json.contains(r#""title":"=1+1""#));
    assert!(json.contains(r#""title":"Музыка, \"да\"\nстрока\\""#));
}

#[test]
fn missing_history_exports_empty_without_creating_database() {
    let f=Fixture::new();let mut out=Vec::new();
    let r=write_history(&f.0,"local",filter(),Format::Json,&mut out).unwrap();
    assert!(!r.exists);assert_eq!(r.rows,0);
    assert_eq!(String::from_utf8(out).unwrap(),"{\"schema_version\":1,\"kind\":\"external_observation_receipts\",\"observations\":[]}\n");
    assert_eq!(fs::read_dir(&f.0).unwrap().count(),0);
}

#[test]
fn rejects_invalid_filter_and_foreign_database_before_output() {
    let f=Fixture::new();let mut out=Vec::new();
    assert!(matches!(write_history(&f.0,"local",Filter{lo_ms:-1,..filter()},Format::Csv,&mut out),
        Err(ReportError::Store(StoreError::InvalidInput))));
    drop(Store::open(&f.0.join("external-history.sqlite3")).unwrap());
    assert!(matches!(write_history(&f.0,"local",filter(),Format::Csv,&mut out),
        Err(ReportError::Store(StoreError::ForeignDatabase))));
    assert!(out.is_empty());
}

struct Broken;
impl Write for Broken {
    fn write(&mut self,_:&[u8])->io::Result<usize>{Err(io::Error::other("destination failed"))}
    fn flush(&mut self)->io::Result<()>{Ok(())}
}
#[test]
fn destination_errors_propagate() {
    let f=Fixture::new();let mut db=f.open();let a=db.begin("local").unwrap();
    db.append("local",a,receipt(1,20,"track")).unwrap();
    assert!(matches!(write_history(&f.0,"local",filter(),Format::Json,&mut Broken),Err(ReportError::Io(_))));
}

struct Concurrent<'a> {db:&'a mut ExternalHistory,id:i64,inserted:bool,buf:Vec<u8>}
impl Write for Concurrent<'_> {
    fn write(&mut self,bytes:&[u8])->io::Result<usize> {
        if !self.inserted && self.buf.len()>500 {
            self.db.append("local",self.id,receipt(1,11,"backdated")).unwrap();
            self.inserted=true;
        }
        self.buf.extend_from_slice(bytes);Ok(bytes.len())
    }
    fn flush(&mut self)->io::Result<()>{Ok(())}
}
#[test]
fn concurrent_backdated_insert_is_excluded_from_one_snapshot() {
    let f=Fixture::new();let mut db=f.open();let a=db.begin("local").unwrap();let b=db.begin("local").unwrap();
    for seq in 1..=130 {db.append("local",a,receipt(seq,seq+20,"track")).unwrap();}
    let mut out=Concurrent{db:&mut db,id:b,inserted:false,buf:Vec::new()};
    let result=write_history(&f.0,"local",filter(),Format::Csv,&mut out).unwrap();
    assert!(out.inserted);assert_eq!(result.rows,130);
    assert!(!String::from_utf8(out.buf).unwrap().contains("backdated"));
    let mut fresh=Vec::new();
    assert_eq!(write_history(&f.0,"local",filter(),Format::Csv,&mut fresh).unwrap().rows,131);
}
