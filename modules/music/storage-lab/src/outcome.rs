use super::{StoreError, StoredOutcome};

pub(super) fn parse(value: Option<&str>) -> Result<Option<StoredOutcome>, StoreError> {
    Ok(match value {
        None => None,
        Some("natural_end") => Some(StoredOutcome::NaturalEnd),
        Some("skipped") => Some(StoredOutcome::Skipped),
        Some("stopped") => Some(StoredOutcome::Stopped),
        Some("failed") => Some(StoredOutcome::Failed),
        Some("interrupted") => Some(StoredOutcome::Interrupted),
        Some(_) => return Err(StoreError::ForeignDatabase),
    })
}
