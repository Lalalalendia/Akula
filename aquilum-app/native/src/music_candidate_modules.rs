// The non-release bound-helper candidate uses the exact Windows admission
// code exercised by the existing isolated integration tests.
#[cfg(all(windows, feature = "music-control-preview", debug_assertions, not(test)))]
#[path = "music_helper/admission.rs"] mod admission;
#[cfg(all(windows, feature = "music-control-preview", debug_assertions, not(test)))]
#[path = "music_helper/job.rs"] mod job;
#[cfg(all(windows, feature = "music-control-preview", debug_assertions, not(test)))]
#[path = "music_helper/process_api.rs"] mod process_api;
#[cfg(all(windows, feature = "music-control-preview", debug_assertions, not(test)))]
#[path = "music_helper/music_pipes.rs"] mod music_pipes;
#[cfg(all(windows, feature = "music-control-preview", debug_assertions, not(test)))]
#[path = "music_helper/candidate.rs"] mod music_candidate;
