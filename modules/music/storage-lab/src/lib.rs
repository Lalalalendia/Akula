//! Account-scoped SQLite history for confirmed normal-speed audio intervals.
//! The host owns session IDs, clock mapping, fencing and exclusive recovery.
#![forbid(unsafe_code)]

mod sessions;
mod progress;
mod open;
mod frames;
mod outcome;
mod ownership;
pub mod writer;
#[cfg(feature = "playback-adapter")]
pub mod tracking;
pub mod managed; pub mod external;
pub use frames::{FrameProgress, FrameReceipt, FrameTotals};
pub use progress::Progress;

use rusqlite::{Connection, named_params};

// Storage is separate from the dependency-free audio domain.

const APPLICATION_ID: i64 = 1095454037;
const VERSION: i64 = 3;

#[derive(Debug)]
pub enum StoreError {
    Sql(rusqlite::Error),
    ForeignDatabase,
    InvalidInput,
    Conflict,
    UnknownSession,
    ActiveSession,
}

impl From<rusqlite::Error> for StoreError {
    fn from(value: rusqlite::Error) -> Self {
        Self::Sql(value)
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum StoredOutcome {
    NaturalEnd,
    Skipped,
    Stopped,
    Failed,
    Interrupted,
}

impl StoredOutcome {
    fn sql(self) -> &'static str {
        match self {
            Self::NaturalEnd => "natural_end",
            Self::Skipped => "skipped",
            Self::Stopped => "stopped",
            Self::Failed => "failed",
            Self::Interrupted => "interrupted",
        }
    }
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct Totals {
    pub wall_ms: i64,
    pub track_audio_ms: i64,
}

pub struct Store {
    conn: Connection,
}

impl Store {
    /// [lo, hi), UTC milliseconds; crossfade contributes only once to wall_ms.
    pub fn totals(&self, account: &str, lo: i64, hi: i64) -> Result<Totals, StoreError> {
        valid_text(account, 128)?;
        if lo < 0 || hi <= lo {
            return Err(StoreError::InvalidInput);
        }
        Ok(self.conn.query_row(
            include_str!("totals.sql"),
            named_params! { ":account": account, ":lo": lo, ":hi": hi },
            |r| Ok(Totals { wall_ms: r.get(0)?, track_audio_ms: r.get(1)? }),
        )?)
    }
}

fn valid_text(value: &str, max_bytes: usize) -> Result<(), StoreError> {
    if value.trim().is_empty() || value.len() > max_bytes || value.contains('\0') {
        return Err(StoreError::InvalidInput);
    }
    Ok(())
}
