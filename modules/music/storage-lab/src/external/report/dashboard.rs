//! Period totals and bounded rankings from a single committed read snapshot.
use super::{Bounds,Report,ReportError,query,snapshot,ranking::{Rankings,dashboard_rankings}};
use crate::valid_text;
use std::path::Path;

pub const DASHBOARD_LIMIT:usize=10;
#[derive(Clone,Debug,Eq,PartialEq)]
pub struct Dashboard {
    pub report:Report,
    /// Today, Monday-start week, calendar month, all time.
    pub rankings:[Rankings;4],
}

/// Run on the bounded background report reader. At most 120 labels in
/// the result, with explicit truncation; no history writes. The total
/// query plus three metadata groupings share one SQLite read transaction.
pub fn read_dashboard(directory:&Path,scope:&str,bounds:Bounds)->Result<Dashboard,ReportError> {
    valid_text(scope,128)?;
    bounds.validate()?;
    let result=snapshot::read(directory,|conn|Ok((
        query::totals(conn,scope,bounds)?,
        dashboard_rankings(conn,scope,bounds,DASHBOARD_LIMIT)?,
    )))?;
    let exists=result.is_some();
    let (totals,rankings)=result.unwrap_or_default();
    Ok(Dashboard{report:Report{bounds,exists,totals},rankings})
}
