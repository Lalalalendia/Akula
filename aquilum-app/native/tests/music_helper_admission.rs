//! Windows-only read-only admission tests. No runtime host integration.
#![cfg(windows)]
#[path = "../src/music_helper/admission.rs"]
mod admission;
#[path = "../src/music_helper/job.rs"]
mod job;
#[path = "../src/music_helper/process_api.rs"] mod process_api;
#[path = "../src/music_helper/music_pipes.rs"] mod music_pipes;
