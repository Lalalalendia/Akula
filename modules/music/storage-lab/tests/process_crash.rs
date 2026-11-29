//! Real process termination after a committed and an uncommitted write.
use akula_music::TrackKey;
use akula_music_storage::{Progress, Store, StoredOutcome};
use rusqlite::{Connection, TransactionBehavior, params};
use std::{
    path::{Path, PathBuf}, process::{Child, Command, Stdio},
    thread, time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

const CHILD_ENV: &str = "AKULA_MUSIC_CRASH_WITNESS_DIR";

struct Fixture(PathBuf);
impl Fixture {
    fn new() -> Self {
        let stamp=SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos();
        let path=std::env::temp_dir().join(format!("akula-music-crash-{}-{stamp}",std::process::id()));
        std::fs::create_dir(&path).unwrap();
        Self(path)
    }
}
impl Drop for Fixture {
    fn drop(&mut self) { let _=std::fs::remove_dir_all(&self.0); }
}

struct Process(Child);
impl Drop for Process {
    fn drop(&mut self) {
        let _=self.0.kill();
        let _=self.0.wait();
    }
}

fn writer(dir: &Path) {
    let path=dir.join("history.sqlite3");
    {
        let mut db=Store::open(&path).unwrap();
        db.begin("owner","a",&TrackKey::new("local","witness").unwrap(),10_000).unwrap();
        db.checkpoint("owner","a",1,1000,2000).unwrap();
    }
    let mut conn=Connection::open(&path).unwrap();
    conn.pragma_update(None,"foreign_keys","ON").unwrap();
    conn.pragma_update(None,"synchronous","FULL").unwrap();
    let tx=conn.transaction_with_behavior(TransactionBehavior::Immediate).unwrap();
    tx.execute("INSERT INTO segment VALUES(?1,?2,?3,?4)",params!["a",2,2000,3000]).unwrap();
    // Signal only after the uncommitted write. The parent kills this process;
    // neither Transaction::drop nor the orderly finish API runs in the child.
    std::fs::write(dir.join("ready"),b"uncommitted").unwrap();
    loop { thread::park(); }
}

#[test]
fn crash_writer_child() {
    // Helper selected only by the parent test; a regular test run is a no-op.
    if let Some(dir)=std::env::var_os(CHILD_ENV) { writer(Path::new(&dir)); }
}

#[test]
fn process_kill_preserves_commit_but_not_uncommitted_segment() {
    let f=Fixture::new();
    let mut child=Process(Command::new(std::env::current_exe().unwrap())
        .args(["--exact","crash_writer_child","--nocapture"])
        .env(CHILD_ENV,&f.0)
        .stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null())
        .spawn().unwrap());
    let deadline=Instant::now()+Duration::from_secs(10);
    while !f.0.join("ready").exists() {
        assert!(child.0.try_wait().unwrap().is_none(),"writer exited before transaction witness");
        assert!(Instant::now()<deadline,"writer transaction not ready");
        thread::sleep(Duration::from_millis(5));
    }
    child.0.kill().unwrap();
    assert!(!child.0.wait().unwrap().success());
    let mut db=Store::open(&f.0.join("history.sqlite3")).unwrap();
    let committed=Progress{last_seq:1,last_end_utc_ms:Some(2000),track_audio_ms:1000,outcome:None};
    assert_eq!(db.progress("owner","a").unwrap(),committed);
    assert_eq!(db.totals("owner",0,10_000).unwrap().track_audio_ms,1000);
    // This test owns the child's lifecycle and knows it has died.
    assert!(db.finish("owner","a",StoredOutcome::Interrupted).unwrap());
    assert_eq!(db.progress("owner","a").unwrap(),Progress{outcome:Some(StoredOutcome::Interrupted),..committed});
    assert!(db.checkpoint("owner","a",2,2000,3000).is_err());
}
