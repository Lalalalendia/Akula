use super::{MediaStatus,Observer};
use std::time::Instant;

impl Observer {
    /// Observe once and return only this sample's estimated progress,
    /// rounded down independently. Never transfer fractional carry from
    /// another track or use the cumulative window total as a DB receipt.
    pub fn observe_delta_ms(&mut self,status:&MediaStatus,started:Instant,received:Instant)->u64 {
        let before=self.ticks;
        self.observe(status,started,received);
        u64::try_from((self.ticks-before)/10_000).unwrap_or(u64::MAX)
    }
}
