//! Cumulative device-confirmed duration, independent of UTC intervals.
mod begin;
mod write;
mod read;
mod totals; mod numbers;
pub use totals::FrameTotals;

use akula_music::playback::Ticket;
use crate::{StoreError, StoredOutcome};

/// A trusted playback owner's cumulative receipt. Never use decoded frames
/// or a seek position here. The sample rate must remain fixed for a session.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct FrameReceipt {
    pub ticket: Ticket,
    pub sample_rate: u32,
    pub confirmed_frames: u64,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct FrameProgress {
    pub owner: u64,
    pub generation: u64,
    pub revision: u64,
    pub sample_rate: u32,
    pub confirmed_frames: u64,
    pub outcome: Option<StoredOutcome>,
}

impl FrameProgress {
    /// Round down once from cumulative frames, not once per checkpoint.
    pub fn listened_ms(self) -> u64 {
        // Stored rows are validated; rate must be in the supported range.
        if self.sample_rate == 0 { return 0; }
        ((u128::from(self.confirmed_frames)*1000/u128::from(self.sample_rate))
            .min(u128::from(u64::MAX))) as u64
    }
}

fn positive(value: u64) -> Result<i64, StoreError> {
    i64::try_from(value).ok().filter(|v| *v > 0).ok_or(StoreError::InvalidInput)
}
fn rate(value: u32) -> Result<i64, StoreError> {
    if !(8000..=384000).contains(&value) { return Err(StoreError::InvalidInput); }
    Ok(i64::from(value))
}
fn receipt(value: FrameReceipt) -> Result<(i64,i64,i64,i64,i64), StoreError> {
    let owner=positive(value.ticket.owner().get())?;
    let generation=positive(value.ticket.session())?;
    let revision=positive(value.ticket.revision())?;
    let rate=rate(value.sample_rate)?;
    let frames=i64::try_from(value.confirmed_frames).map_err(|_| StoreError::InvalidInput)?;
    if revision < generation { return Err(StoreError::InvalidInput); }
    Ok((owner,generation,revision,rate,frames))
}
