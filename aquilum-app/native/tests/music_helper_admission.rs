//! Windows-only read-only admission tests. No runtime host integration.
#![cfg(windows)]
#[path = "../src/music_helper/admission.rs"]
mod admission;
#[path = "../src/music_helper/job.rs"]
mod job;
