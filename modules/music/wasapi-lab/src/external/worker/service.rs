//! Retain the old helper service API while sharing the portable implementation.
pub use akula_music::external::worker::service::serve;

#[cfg(windows)]
pub fn serve_native(input: &mut impl std::io::Read, output: &mut impl std::io::Write) -> std::io::Result<()> {
    crate::direct_service::route(input, output, super::native::open_service)
}
