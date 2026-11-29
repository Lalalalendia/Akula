//! Read-only, consistent period totals for estimated external playback.
mod query; mod snapshot; pub mod ranking; pub mod dashboard;
pub mod worker; pub mod history;

use super::ExternalTotals;
use crate::{StoreError,valid_text};
use std::{io,path::Path};

/// The host computes independent local calendar boundaries and converts
/// them to UTC milliseconds. A week may start before or after a month.
/// Every window ends at the same exclusive cutoff.
#[derive(Clone,Copy,Debug,Eq,PartialEq)]
pub struct Bounds {
    pub day_start_ms:i64,
    pub week_start_ms:i64,
    pub month_start_ms:i64,
    pub end_ms:i64,
}
impl Bounds {
    fn validate(self)->Result<(),ReportError> {
        if self.end_ms<=0 || [self.day_start_ms,self.week_start_ms,self.month_start_ms]
            .iter().any(|&v|v<0 || v>=self.end_ms) {
            return Err(StoreError::InvalidInput.into());
        }
        Ok(())
    }
}

/// All four totals come from one committed read snapshot. The all-time
/// window starts at the Unix epoch; future report timestamps are excluded.
#[derive(Clone,Copy,Debug,Default,Eq,PartialEq)]
pub struct PeriodTotals {
    pub day:ExternalTotals,
    pub week:ExternalTotals,
    pub month:ExternalTotals,
    pub all_time:ExternalTotals,
}
#[derive(Clone,Copy,Debug,Eq,PartialEq)]
pub struct Report {
    pub bounds:Bounds,
    pub exists:bool,
    pub totals:PeriodTotals,
}
#[derive(Debug)]
pub enum ReportError {
    Store(StoreError),
    Io(io::Error),
    InvalidDirectory,
    InvalidFile,
}
impl From<StoreError> for ReportError {
    fn from(e:StoreError)->Self {Self::Store(e)}
}
impl From<rusqlite::Error> for ReportError {
    fn from(e:rusqlite::Error)->Self {Self::Store(e.into())}
}
impl From<io::Error> for ReportError {
    fn from(e:io::Error)->Self {Self::Io(e)}
}

/// Call only on a background owner. Existing private app data directory,
/// fixed filename, no CREATE flag, no schema migration or history writes.
/// WAL may require its ordinary SQLite sidecars; not an immutable snapshot.
pub fn read_report(directory:&Path,scope:&str,bounds:Bounds)->Result<Report,ReportError> {
    valid_text(scope,128)?;
    bounds.validate()?;
    let result=snapshot::read(directory,|conn|Ok(query::totals(conn,scope,bounds)?))?;
    Ok(Report{bounds,exists:result.is_some(),totals:result.unwrap_or_default()})
}
