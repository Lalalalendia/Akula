use crate::{Store, StoreError};
use akula_music::{TrackKey, playback::Ticket};
mod insert;

impl Store {
    /// Explicit frame-mode session. Raw lab API; not an ownership protocol.
    pub fn begin_frames(&mut self, account: &str, id: &str, track: &TrackKey,
        duration_ms: i64, load: Ticket, sample_rate: u32) -> Result<bool, StoreError>
    {
        self.begin_inner(account,id,track,duration_ms,load,sample_rate,false)
    }

    /// The private managed writer has a live OS lock and a freshly allocated
    /// owner. Mark its row in the same transaction, before it can play.
    pub(crate) fn begin_managed_frames(&mut self, account: &str, id: &str, track: &TrackKey,
        duration_ms: i64, load: Ticket, sample_rate: u32) -> Result<bool, StoreError>
    {
        self.begin_inner(account,id,track,duration_ms,load,sample_rate,true)
    }
}
