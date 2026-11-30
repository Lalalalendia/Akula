//! Combined pinned-image, creation-time job and private stdio handoff.
//! Candidate startup shares the same installed-image handoff as tests.
#[cfg(test)] #[path = "handoff_stdio_tests.rs"] mod tests;
use super::{PinnedImage, check_process_image, revalidate, denied};
use crate::{job::Job, music_pipes::{ParentEnds, private_stdio}, process_api::Process};
use std::io;

pub(super) struct Session {
    job: Option<Job>,
    process: Process,
    pipes: Option<ParentEnds>,
    _pins: PinnedImage,
}
impl Session {
    pub(super) fn launch(pins: PinnedImage) -> io::Result<Self> {
        revalidate(&pins)?;
        let job = Job::new()?;
        let (parent, child) = private_stdio()?;
        let process = {
            let mut attributes = job.stdio_attributes(child.handles())?;
            Process::create(&pins.path, "--stdio-v2", Some(&mut attributes))?
        };
        // No child-side pipe handle remains open in the parent when resumed.
        drop(child);
        if !job.contains(process.handle())? { return Err(denied("music helper escaped job")); }
        check_process_image(&pins, &process.image_path()?)?;
        revalidate(&pins)?;
        process.resume()?;
        Ok(Self { job: Some(job), process, pipes: Some(parent), _pins: pins })
    }
    pub(super) fn take_pipes(&mut self) -> io::Result<ParentEnds> {
        self.pipes.take().ok_or_else(|| io::Error::other("music pipes already transferred"))
    }
    pub(super) fn wait(&self, milliseconds: u32) -> io::Result<Option<u32>> {
        self.process.wait_exit(milliseconds)
    }
    pub(super) fn cancel(&mut self) -> io::Result<()> {
        // Closing the sole job handle also releases child-side blocked I/O.
        drop(self.job.take());
        if self.wait(5000)?.is_none() {
            return Err(io::Error::new(io::ErrorKind::TimedOut, "music job termination not observed"));
        }
        Ok(())
    }
}
