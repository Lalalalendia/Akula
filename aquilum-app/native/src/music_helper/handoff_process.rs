//! Fixed rejected-argv, no-inheritance witness using the shared boundary.
use crate::process_api::Process;
use std::{io, path::{Path, PathBuf}};

pub(super) struct Suspended(Process);
impl Suspended {
    pub(super) fn create(path: &Path) -> io::Result<Self> {
        Process::create(path, "--admission-witness-invalid", None).map(Self)
    }
    pub(super) fn image_path(&self) -> io::Result<PathBuf> { self.0.image_path() }
    pub(super) fn resume_and_wait(self) -> io::Result<u32> {
        self.0.resume()?;
        self.0.wait_exit(10_000)?.ok_or_else(||
            io::Error::new(io::ErrorKind::TimedOut, "music helper witness timed out"))
    }
}
