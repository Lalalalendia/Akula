use super::{FrameProgress, numbers::nonnegative};
use crate::{Store, StoreError, valid_text, outcome};
use rusqlite::{Connection, OptionalExtension};

pub(super) fn read(conn: &Connection, account: &str, id: &str) -> Result<FrameProgress, StoreError> {
    let row=conn.query_row(
        "SELECT f.owner,f.generation,f.revision,f.sample_rate,f.frames,s.outcome
         FROM frame_counter f JOIN session s ON s.id=f.session_id
         WHERE s.account=?1 AND s.id=?2",[account,id],
        |r| Ok((nonnegative(r,0)?,nonnegative(r,1)?,nonnegative(r,2)?,
                 r.get::<_,u32>(3)?,nonnegative(r,4)?,r.get::<_,Option<String>>(5)?)),
    ).optional()?.ok_or(StoreError::UnknownSession)?;
    Ok(FrameProgress { owner:row.0,generation:row.1,revision:row.2,
        sample_rate:row.3,confirmed_frames:row.4,outcome:outcome::parse(row.5.as_deref())? })
}

impl Store {
    pub fn frame_progress(&self, account: &str, id: &str) -> Result<FrameProgress, StoreError> {
        valid_text(account,128)?;
        valid_text(id,128)?;
        read(&self.conn,account,id)
    }
}
