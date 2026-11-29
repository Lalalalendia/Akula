//! Real suspended and running child witnesses with bounded waits.
#[path = "job_witness_process.rs"] mod process;
use super::Job;
use process::{Child, CHILD_CASE, duplicate_from, exited};
use std::{
    fs, os::windows::io::AsRawHandle, path::{Path, PathBuf},
    process::{Command, Stdio}, thread, time::{Duration, Instant},
};

const OWNER_CASE: &str = "job::tests::owner_entry";
const DIR_ENV: &str = "AKULA_MUSIC_JOB_WITNESS_DIR";
const MODE_ENV: &str = "AKULA_MUSIC_JOB_WITNESS_MODE";
const FIXTURE_LIFETIME: Duration = Duration::from_secs(30);

fn exact_entry(name: &str) -> bool {
    let args: Vec<_> = std::env::args_os().collect();
    args.windows(2).any(|a| a[0] == "--exact" && a[1] == name)
        && args.iter().any(|a| a == "--ignored")
}

fn fixture_dir() -> PathBuf {
    let dir = PathBuf::from(std::env::var_os(DIR_ENV).expect("private witness directory required"));
    assert!(dir.is_absolute() && dir.is_dir());
    dir
}

#[test]
#[ignore = "fixture entry, invoked only by the hard-kill test"]
fn child_entry() {
    // --include-ignored is used by a different test in this same target.
    // It must not start a fixture or sleep during an ordinary suite run.
    if !exact_entry(CHILD_CASE) { return; }
    fs::write(fixture_dir().join("running"), b"running").unwrap();
    thread::sleep(FIXTURE_LIFETIME);
}

#[test]
#[ignore = "fixture entry, invoked only by the hard-kill test"]
fn owner_entry() {
    if !exact_entry(OWNER_CASE) { return; }
    let dir = fixture_dir();
    let mode = std::env::var(MODE_ENV).unwrap();
    assert!(mode == "suspended" || mode == "running");
    let job = Job::new().unwrap();
    let child = Child::spawn(&job).unwrap();
    assert!(job.contains(&child.process).unwrap());
    assert!(!exited(&child.process, 0).unwrap());
    if mode == "running" { child.resume().unwrap(); }
    let pending = dir.join("child-handle.tmp");
    fs::write(&pending, (child.process.as_raw_handle() as usize).to_string()).unwrap();
    fs::rename(&pending, dir.join("child-handle")).unwrap();
    // Keep the sole job handle AND the child's process handle live.
    thread::sleep(FIXTURE_LIFETIME);
    drop(job);
    assert!(exited(&child.process, 5000).unwrap());
}

struct Owner(std::process::Child);
impl Drop for Owner {
    fn drop(&mut self) {
        if self.0.try_wait().ok().flatten().is_none() {
            let _ = self.0.kill();
            let _ = self.0.wait();
        }
    }
}

fn await_file(owner: &mut Owner, path: &Path) {
    let deadline = Instant::now() + Duration::from_secs(10);
    loop {
        if path.is_file() { return; }
        assert!(owner.0.try_wait().unwrap().is_none(), "owner exited before witness barrier");
        assert!(Instant::now() < deadline, "witness barrier timed out");
        thread::sleep(Duration::from_millis(10));
    }
}

fn hard_kill(mode: &str) {
    let dir = tempfile::tempdir().unwrap();
    let mut owner = Owner(Command::new(std::env::current_exe().unwrap())
        .args(["--exact", OWNER_CASE, "--ignored", "--nocapture"])
        .env(DIR_ENV, dir.path()).env(MODE_ENV, mode)
        .stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::inherit())
        .spawn().unwrap());
    let marker = dir.path().join("child-handle");
    await_file(&mut owner, &marker);
    let raw: usize = fs::read_to_string(marker).unwrap().parse().unwrap();
    let observed = duplicate_from(owner.0.as_raw_handle(), raw).unwrap();
    if mode == "running" { await_file(&mut owner, &dir.path().join("running")); }
    else { assert!(!dir.path().join("running").exists()); }
    assert!(!exited(&observed, 0).unwrap(), "child must still be alive before hard kill");
    // TerminateProcess via Child::kill, not graceful shutdown or Rust Drop.
    owner.0.kill().unwrap();
    assert!(!owner.0.wait().unwrap().success());
    assert!(exited(&observed, 5000).unwrap(), "job-owned child survived owner hard kill");
    println!("AKULA_MUSIC_JOB_HARD_KILL_PASS mode={mode} child_exited=1");
}

#[test]
fn closing_job_terminates_suspended_child_and_fresh_job_restarts() {
    for _ in 0..2 {
        let job = Job::new().unwrap();
        let child = Child::spawn(&job).unwrap();
        assert!(job.contains(&child.process).unwrap());
        assert!(!exited(&child.process, 0).unwrap());
        drop(job);
        assert!(exited(&child.process, 5000).unwrap());
    }
}

#[test]
fn hard_killed_owner_cannot_leave_suspended_child() { hard_kill("suspended"); }

#[test]
fn hard_killed_owner_cannot_leave_running_child() { hard_kill("running"); }
