//! Modern Windows helper. The host owns lifetime, custody and pipe admission.
use std::process::ExitCode;

#[cfg(windows)]
fn main() -> ExitCode {
    let mut args = std::env::args_os().skip(1);
    if args.next().as_deref() != Some(std::ffi::OsStr::new("--stdio-v4")) || args.next().is_some() {
        eprintln!("Akula music helper: private stdio v4 only");
        return ExitCode::FAILURE;
    }
    let (stdin, stdout) = (std::io::stdin(), std::io::stdout());
    match akula_music_wasapi_lab::external::worker::service::serve_native(
        &mut stdin.lock(), &mut stdout.lock(),
    ) {
        Ok(()) => ExitCode::SUCCESS,
        Err(_) => {
            // Fixed diagnostic: never emit session metadata or input bytes.
            eprintln!("Akula music helper: protocol or backend failure");
            ExitCode::FAILURE
        }
    }
}

#[cfg(not(windows))]
fn main() -> ExitCode {
    eprintln!("Akula music helper requires modern Windows");
    ExitCode::FAILURE
}
