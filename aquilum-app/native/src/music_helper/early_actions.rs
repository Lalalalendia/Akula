pub(crate) fn run() {
    #[cfg(all(windows,feature="music-control-preview",debug_assertions,not(test)))]
    if std::env::args_os().nth(1).as_deref()==Some(std::ffi::OsStr::new("--music-helper-self-test")) {
        std::process::exit(i32::from(crate::music_candidate::check().is_err()));
    }
    crate::args::run_w4_pilot_if_requested();
}
