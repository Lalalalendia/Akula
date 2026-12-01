//! Isolated, opt-in Windows audio lab; not linked by the installed application.
#[cfg(any(test, windows))] mod packet;
pub mod pump; pub mod decode_buffer; pub mod external;
pub mod decode_worker; pub mod output_worker; pub mod direct_player; #[cfg(windows)] mod direct_service;
#[cfg(windows)] pub mod decoder; #[cfg(windows)] pub mod volume;
#[cfg(windows)] mod output;
#[cfg(windows)] pub use output::{OutputError, WasapiOutput};
