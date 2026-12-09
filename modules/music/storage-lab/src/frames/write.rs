use super::{FrameProgress, FrameReceipt, receipt, read};
use crate::{Store, StoreError, StoredOutcome, valid_text};
use rusqlite::{TransactionBehavior, params};

impl Store {
    /// Persist the cumulative high-water mark, never a delta. Missing
    /// intermediate checkpoints are fine; older revisions and regressions
    /// are rejected. Returns the committed receipt for acknowledgment.
    pub fn checkpoint_frames(&mut self, account: &str, id: &str, value: FrameReceipt)
        -> Result<FrameProgress, StoreError>
    {
        self.write_frames(account,id,value,None)
    }

    /// Last counter and outcome are committed together, never separately.
    pub fn finish_frames(&mut self, account: &str, id: &str, value: FrameReceipt,
        outcome: StoredOutcome) -> Result<FrameProgress, StoreError>
    {
        self.write_frames(account,id,value,Some(outcome))
    }

    fn write_frames(&mut self, account: &str, id: &str, value: FrameReceipt,
        outcome: Option<StoredOutcome>) -> Result<FrameProgress, StoreError>
    {
        valid_text(account,128)?;
        valid_text(id,128)?;
        let (owner,generation,revision,rate,frames)=receipt(value)?;
        let tx=self.conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let old=read::read(&tx,account,id)?;
        validate_receipt(&old,(owner,generation,revision,rate,frames))?;
        let exact=old.revision==revision as u64 && old.confirmed_frames==frames as u64;
        if old.outcome.is_some() {
            if !exact || outcome.is_some_and(|o| Some(o)!=old.outcome) {
                return Err(StoreError::Conflict);
            }
            tx.commit()?;
            return Ok(old);
        }
        if !exact {
            tx.execute("UPDATE frame_counter SET revision=?1,frames=?2 WHERE session_id=?3",
                params![revision,frames,id])?;
        }
        if let Some(o)=outcome {
            tx.execute("UPDATE session SET outcome=?1 WHERE id=?2 AND account=?3",
                params![o.sql(),id,account])?;
        }
        tx.commit()?;
        Ok(FrameProgress { revision:revision as u64, confirmed_frames:frames as u64,
            outcome, ..old })
    }
}

fn validate_receipt(old:&FrameProgress,(owner,generation,revision,rate,frames):(i64,i64,i64,i64,i64))->Result<(),StoreError> {
    if old.owner!=owner as u64 || old.generation!=generation as u64
        || old.sample_rate!=rate as u32 || old.revision>revision as u64
        || old.confirmed_frames>frames as u64
    { return Err(StoreError::Conflict); }
    Ok(())
}
