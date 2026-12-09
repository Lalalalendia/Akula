use super::super::{FrameReceipt, receipt};
use crate::{Store, StoreError, valid_text};
use akula_music::{TrackKey, playback::Ticket};
use rusqlite::{OptionalExtension, TransactionBehavior, params};

impl Store {
    pub(in crate::frames) fn begin_inner(&mut self, account: &str, id: &str, track: &TrackKey,
        duration_ms: i64, load: Ticket, sample_rate: u32, managed: bool) -> Result<bool, StoreError>
    {
        validate_begin(account,id,track,duration_ms,load)?;
        let (owner,generation,revision,rate,frames)=receipt(FrameReceipt {
            ticket:load, sample_rate, confirmed_frames:0,
        })?;
        let tx=self.conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let existing: Option<(String,String,String,i64)> = tx.query_row(
            "SELECT account,provider,track,duration_ms FROM session WHERE id=?1",[id],
            |r| Ok((r.get(0)?,r.get(1)?,r.get(2)?,r.get(3)?)),
        ).optional()?;
        if let Some((a,p,t,d))=existing {
            verify_existing(&tx,id,(a,p,t,d),(account,track,duration_ms),(owner,generation,rate),managed)?;
            tx.commit()?;
            return Ok(false);
        }
        tx.execute("INSERT INTO session VALUES(?1,?2,?3,?4,?5,NULL)",
            params![id,account,track.provider(),track.id(),duration_ms])?;
        tx.execute("INSERT INTO frame_counter VALUES(?1,?2,?3,?4,?5,?6)",
            params![id,owner,generation,revision,rate,frames])?;
        if managed { tx.execute("INSERT INTO managed_session VALUES(?1)",[id])?; }
        tx.commit()?;
        Ok(true)
    }
}

fn validate_begin(account:&str,id:&str,track:&TrackKey,duration_ms:i64,load:Ticket)->Result<(),StoreError> {
    valid_text(account,128)?;
    valid_text(id,128)?;
    valid_text(track.provider(),64)?;
    valid_text(track.id(),512)?;
    if duration_ms <= 0 || load.session() != load.revision() {
        return Err(StoreError::InvalidInput);
    }
    Ok(())
}

fn verify_existing(tx:&rusqlite::Transaction<'_>,id:&str,(a,p,t,d):(String,String,String,i64),
    (account,track,duration_ms):(&str,&TrackKey,i64),(owner,generation,rate):(i64,i64,i64),managed:bool)
    ->Result<(),StoreError>
{
    if managed { return Err(StoreError::Conflict); }
    if a!=account || p!=track.provider() || t!=track.id() || d!=duration_ms {
        return Err(StoreError::Conflict);
    }
    let bound: Option<(i64,i64,i64)>=tx.query_row(
        "SELECT owner,generation,sample_rate FROM frame_counter WHERE session_id=?1",[id],
        |r| Ok((r.get(0)?,r.get(1)?,r.get(2)?)),
    ).optional()?;
    if bound!=Some((owner,generation,rate)) { return Err(StoreError::Conflict); }
    Ok(())
}
