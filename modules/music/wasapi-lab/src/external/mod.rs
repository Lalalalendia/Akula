//! Compatibility facade: native adapter stays separate from the portable music contract.
#[cfg(windows)] pub mod native;
pub use akula_music::external::*; pub mod worker;
