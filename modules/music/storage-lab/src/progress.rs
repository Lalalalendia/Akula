use super::{Store, StoreError, StoredOutcome, valid_text};
use rusqlite::OptionalExtension;

/// Durable readback, not a live device clock. Intervals are confirmed
/// normal-speed audio supplied by a trusted, fenced host.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct Progress {
    pub last_seq: i64,
    pub last_end_utc_ms: Option<i64>,
    pub track_audio_ms: i64,
    pub outcome: Option<StoredOutcome>,
}

impl Store {
    /// Recover an explicitly identified account/session's committed prefix.
    /// No implicit close and no credit for uncommitted or unknown audio.
    pub fn progress(&self, account: &str, id: &str) -> Result<Progress, StoreError> {
        valid_text(account, 128)?;
        valid_text(id, 128)?;
        let result = self.conn.query_row(
            "SELECT COALESCE(MAX(g.seq),0), MAX(g.end_utc_ms),
                    COALESCE(SUM(g.end_utc_ms-g.start_utc_ms),0), s.outcome
             FROM session s LEFT JOIN segment g ON s.id=g.session_id
             WHERE s.account=?1 AND s.id=?2 GROUP BY s.id",
            [account,id],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get::<_,Option<String>>(3)?)),
        ).optional()?.ok_or(StoreError::UnknownSession)?;
        let outcome = match result.3.as_deref() {
            None => None,
            Some("natural_end") => Some(StoredOutcome::NaturalEnd),
            Some("skipped") => Some(StoredOutcome::Skipped),
            Some("stopped") => Some(StoredOutcome::Stopped),
            Some("failed") => Some(StoredOutcome::Failed),
            Some("interrupted") => Some(StoredOutcome::Interrupted),
            Some(_) => return Err(StoreError::ForeignDatabase),
        };
        Ok(Progress { last_seq:result.0, last_end_utc_ms:result.1,
            track_audio_ms:result.2, outcome })
    }
}
