pub mod analyzer;
pub mod analysis;
pub mod created;
pub mod dataview;
pub mod error;
pub mod guest;
pub mod fields;
pub mod graph;
pub mod headings;
pub mod hits;
pub mod index;
pub mod index_document;
#[cfg(test)]
mod index_tests;
#[cfg(test)]
mod benches;
pub mod metadata;
pub mod models;
pub mod note_date;
pub mod paths;
pub mod progress;
#[cfg(any(test, feature = "shiva-projection-lab"))]
pub(crate) mod projection_visibility;
pub mod query;
pub mod schema;
pub mod service;
pub mod suggest;
pub mod sync;
pub mod tasks;
pub mod wiki;
pub mod worker;

pub use self::{analyzer::ANALYZER_VERSION, models::IndexRevision, service::SearchService};

use std::path::PathBuf;
use std::sync::Arc;

pub type ChangeNotifier = Arc<dyn Fn(Vec<PathBuf>) + Send + Sync>;
pub type IndexNotifier = Arc<dyn Fn(IndexRevision) + Send + Sync>;
