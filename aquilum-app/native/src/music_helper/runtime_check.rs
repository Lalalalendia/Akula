//! Debug-only actual-host admission and handshake witness. Never issue List or controls.
use super::{compiled_identity, supervisor};
use akula_music::external::ipc::supervisor::Phase;
use std::{ffi::OsStr, io, thread, time::{Duration, Instant}};

fn check() -> io::Result<()> {
    let identity = compiled_identity().ok_or_else(|| io::Error::other("unbound music host"))?;
    let mut worker = supervisor(identity)?;
    let end = Instant::now() + Duration::from_secs(15);
    while worker.phase() == Phase::Opening && Instant::now() < end {
        thread::sleep(Duration::from_millis(10));
    }
    let ready = worker.phase() == Phase::Ready;
    worker.stop();
    let end = Instant::now() + Duration::from_secs(8);
    while !worker.join_finished() {
        if Instant::now() >= end { return Err(io::Error::other("helper teardown timeout")); }
        thread::sleep(Duration::from_millis(10));
    }
    if ready && worker.phase() == Phase::Closed { Ok(()) }
    else { Err(io::Error::other("helper admission or handshake failed")) }
}

pub(crate) fn check_debug_cli() {
    let mut args = std::env::args_os().skip(1);
    if args.next().as_deref() == Some(OsStr::new("--music-helper-self-test")) && args.next().is_none() {
        std::process::exit(i32::from(check().is_err()));
    }
}
