//! Join Search planning with the existing Files rename transaction.
use crate::files::error::FileCommandError;
use crate::files::rename::{rename_with_plan, Renamed};
use crate::search::SearchService;
use std::path::Path;

/// Compatibility adapter for the existing files::rename::rename_with_links API.
pub fn rename_with_links(
    service: &SearchService,
    old_path: &Path,
    new_path: &Path,
) -> Result<Renamed, FileCommandError> {
    rename_with_plan(old_path, new_path, || {
        service
            .plan_links_for_rename(old_path, new_path)
            .map_err(|error| FileCommandError::Task {
                message: error.to_string(),
            })
    })
}
