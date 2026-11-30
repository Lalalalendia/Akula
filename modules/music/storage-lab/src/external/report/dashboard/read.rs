use super::{Dashboard,DASHBOARD_LIMIT,activity};
use super::super::{Bounds,Report,ReportError,query,snapshot,ranking::dashboard_rankings};
use crate::valid_text;
use std::path::Path;

/// Totals, rankings and bounded activity all share the same committed snapshot.
pub fn read_dashboard(directory:&Path,scope:&str,bounds:Bounds)->Result<Dashboard,ReportError> {
    valid_text(scope,128)?;
    bounds.validate()?;
    let result=snapshot::read(directory,|conn|Ok((
        query::totals(conn,scope,bounds)?,
        dashboard_rankings(conn,scope,bounds,DASHBOARD_LIMIT)?,
        activity::read(conn,scope,bounds)?,
    )))?;
    let exists=result.is_some();
    let (totals,rankings,activity)=match result {
        Some(value)=>value,
        None=>(Default::default(),Default::default(),activity::empty(bounds)),
    };
    Ok(Dashboard{report:Report{bounds,exists,totals},rankings,activity})
}
