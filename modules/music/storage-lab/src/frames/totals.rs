use crate::{Store, StoreError, valid_text};

/// Lifetime totals of frame-mode sessions only. Do not add these to the
/// UTC interval query for the same session; the modes are mutually exclusive.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct FrameTotals {
    pub listened_ms: u64,
    pub sessions_with_audio: u64,
    pub qualified_sessions: u64,
    pub qualified_tracks: u64,
}

impl Store {
    /// Round once per session, including active/failed partial sessions.
    /// Qualification policy: >= 30 seconds or the full shorter track.
    /// This is not a UTC day histogram or human crossfade-union duration.
    pub fn frame_totals(&self, account: &str) -> Result<FrameTotals, StoreError> {
        valid_text(account,128)?;
        Ok(self.conn.query_row(include_str!("totals.sql"),[account], |r| {
            Ok(FrameTotals { listened_ms:r.get(0)?, sessions_with_audio:r.get(1)?,
                qualified_sessions:r.get(2)?, qualified_tracks:r.get(3)? })
        })?)
    }
}
