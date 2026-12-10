//! Immutable link rewrite plan passed between planning and file execution.
use std::path::PathBuf;

pub struct LinkRewrite {
    pub path: PathBuf,
    pub original: String,
    pub original_hash: String,
    pub content: String,
}
