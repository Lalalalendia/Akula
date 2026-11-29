//! Isolated, opt-in WASAPI output; not linked by the installed application.
#[cfg(any(test, windows))]
mod packet;
pub mod pump;
#[cfg(windows)] mod output;
#[cfg(windows)]
pub use output::{OutputError, WasapiOutput};
