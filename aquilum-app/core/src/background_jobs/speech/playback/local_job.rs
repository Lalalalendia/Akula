use super::super::{Error, KIND, Queue, Result, fingerprint, local_file};
use crate::background_jobs::{JOB_FIELDS, Job, read_job};
use rusqlite::OptionalExtension;
use std::path::Path;

pub fn local_job(
    queue: &Queue,
    source: &Path,
    check: &mut impl FnMut() -> Result<()>,
) -> Result<Option<Job>> {
    let source = local_file(source)?;
    let name = source
        .to_str()
        .ok_or_else(|| Error::Invalid("media path is not representable as UTF-8".into()))?;
    let db_error = crate::background_jobs::Error::from;
    let exists: bool = queue
        .connection
        .query_row(
            "SELECT EXISTS(SELECT 1 FROM jobs WHERE kind = ?1 AND source = ?2)",
            (KIND, name),
            |row| row.get(0),
        )
        .map_err(db_error)?;
    if !exists {
        return Ok(None);
    }
    let revision = fingerprint(&source, check)?;
    let job = queue
        .connection
        .query_row(
            &format!(
                "SELECT {JOB_FIELDS} FROM jobs WHERE kind = ?1 AND source = ?2 AND revision = ?3
                 ORDER BY CASE WHEN state = 'completed' THEN 0 WHEN committed > 0 THEN 1 ELSE 2 END,
                          committed DESC, id DESC LIMIT 1"
            ),
            (KIND, name, &revision.digest),
            read_job,
        )
        .optional()
        .map_err(db_error)?;
    revision.verify(&source)?;
    Ok(job)
}
