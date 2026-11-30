//! Period totals and bounded rankings from a single committed read snapshot.
use super::{Report,ranking::Rankings}; mod read; pub mod activity; pub use read::read_dashboard;

pub const DASHBOARD_LIMIT:usize=10;
#[derive(Clone,Debug,Eq,PartialEq)]
pub struct Dashboard {
    pub report:Report,
    /// Today, Monday-start week, calendar month, all time.
    pub rankings:[Rankings;4],
    pub activity:activity::Activity,
}
