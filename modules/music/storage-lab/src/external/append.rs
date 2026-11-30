use super::{ExternalHistory,Observation};
use crate::{StoreError,valid_text};
use rusqlite::{OptionalExtension,TransactionBehavior,params};

impl ExternalHistory {
    /// Commit exactly one estimated receipt. Identical retries return false,
    /// conflicting retries, missing sequences, wrong scope and clock
    /// regression fail closed. Never reconstruct time from an old receipt.
    pub fn append(&mut self,scope:&str,session:i64,r:Observation<'_>)->Result<bool,StoreError> {
        valid_text(scope,128)?;
        if session<=0 {return Err(StoreError::InvalidInput);}
        r.validate()?;
        let tx=self.conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let owns:bool=tx.query_row(
            "SELECT EXISTS(SELECT 1 FROM observation_session s WHERE id=?1 AND scope=?2 AND NOT EXISTS(SELECT 1 FROM observation_retired_session r WHERE r.id=s.id))",
            params![session,scope],|row|row.get(0))?;
        if !owns {return Err(StoreError::UnknownSession);}
        let same:Option<bool>=tx.query_row(
            "SELECT observed_at_ms=?3 AND estimated_ms=?4 AND source=?5 AND title=?6 AND artist=?7 AND album=?8
             FROM observation WHERE session_id=?1 AND seq=?2",
            params![session,r.seq,r.observed_at_ms,r.estimated_ms,r.source,r.title,r.artist,r.album],
            |row|row.get(0)).optional()?;
        if let Some(same)=same {
            if !same {return Err(StoreError::Conflict);}
            tx.commit()?;
            return Ok(false);
        }
        let last:Option<(i64,i64)>=tx.query_row(
            "SELECT seq,observed_at_ms FROM observation WHERE session_id=?1 ORDER BY seq DESC LIMIT 1",
            params![session],|row|Ok((row.get(0)?,row.get(1)?))).optional()?;
        let (seq,stamp)=last.unwrap_or((0,0));
        if seq.checked_add(1)!=Some(r.seq) || r.observed_at_ms<stamp {
            return Err(StoreError::Conflict);
        }
        tx.execute(
            "INSERT INTO observation(session_id,seq,observed_at_ms,estimated_ms,source,title,artist,album)
             VALUES (?1,?2,?3,?4,?5,?6,?7,?8)",
            params![session,r.seq,r.observed_at_ms,r.estimated_ms,r.source,r.title,r.artist,r.album])?;
        tx.commit()?;
        Ok(true)
    }
}
