use super::{TrackedOutput, TrackingError, TrackingState, terminal};
use crate::{FrameReceipt, FrameProgress, StoredOutcome};
use crate::writer::{FrameSession, FrameWriter, WriterError, WriterState};
use akula_music_wasapi_lab::output_worker::{Snapshot, OutputPhase};

impl TrackedOutput {
    pub(super) fn poll(&mut self)->Result<TrackingState,TrackingError> {
        let joined=self.output.join_finished().map_err(TrackingError::Output)?;
        let Some(s)=self.output.snapshot() else { return Ok(TrackingState::Opening); };
        self.check(s)?;
        let outcome=terminal(s.phase);
        if joined && (!s.cleaned || outcome.is_none()) {
            return Err(TrackingError::CleanupIncomplete);
        }
        let Some(rate)=s.sample_rate else {
            // No negotiated audio stream means no frame-mode history row.
            if joined { self.lease=None; self.completed=Some(None); return Ok(TrackingState::Complete(None)); }
            return Ok(TrackingState::Opening);
        };
        let value=FrameReceipt {ticket:s.ticket,sample_rate:rate,confirmed_frames:s.confirmed_frames};
        if self.writer.is_none() { self.open(rate)?; }
        self.poll_writer(s,rate,joined,outcome,value)
    }

    fn poll_writer(&mut self,s:Snapshot,rate:u32,joined:bool,outcome:Option<StoredOutcome>,
        value:FrameReceipt)->Result<TrackingState,TrackingError> {
        let w=self.writer.as_mut().ok_or(TrackingError::Protocol)?;
        // Probe join first, including unreported panic.
        let writer_done=w.join_finished().map_err(|_|TrackingError::Storage)?;
        let state=w.state();
        let committed=match state {
            Some(WriterState::Committed(p))=>Some(p),
            Some(WriterState::Failed)=>return Err(TrackingError::Storage),
            _=>None,
        };
        if let Some(p)=committed {
            validate_committed(p,self.load,s,rate)?;
            self.admitted=true;
        }
        if let Some((last,outcome))=self.finalizing {
            return self.poll_finalizing(writer_done,committed,last,outcome);
        }
        if writer_done { return Err(TrackingError::Storage); }
        if !self.admitted { return Ok(TrackingState::Opening); }
        // Finalize only after stable terminal snapshot and output/decoder join.
        if joined {
            let outcome=outcome.ok_or(TrackingError::Protocol)?;
            match w.try_finish(value,outcome) {
                Ok(())=>self.finalizing=Some((value,outcome)),
                Err(WriterError::Full)=>{},
                Err(_)=>return Err(TrackingError::Storage),
            }
            return Ok(TrackingState::Finishing(committed));
        }
        if self.last!=Some(value) {
            match w.try_checkpoint(value) {
                Ok(())=>self.last=Some(value),
                Err(WriterError::Full)=>{}, // Next tick retries latest cumulative receipt.
                Err(_)=>return Err(TrackingError::Storage),
            }
        }
        Ok(if outcome.is_some() {TrackingState::Finishing(committed)} else {TrackingState::Recording(committed)})
    }

    fn poll_finalizing(&mut self,writer_done:bool,committed:Option<FrameProgress>,
        last:FrameReceipt,outcome:StoredOutcome)->Result<TrackingState,TrackingError> {
        if writer_done {
            let Some(p)=committed else { return Ok(TrackingState::Finishing(None)); };
            if !matches_final(p,last,outcome) { return Err(TrackingError::Protocol); }
            self.lease=None; self.completed=Some(Some(p));
            return Ok(TrackingState::Complete(Some(p)));
        }
        Ok(TrackingState::Finishing(committed))
    }

    fn check(&self,s:Snapshot)->Result<(),TrackingError> {
        if s.ticket.owner()!=self.load.owner() || s.ticket.session()!=self.load.session()
            || s.ticket.revision()<self.load.revision()
        {return Err(TrackingError::InvalidSession);}
        if self.writer.is_none() && (s.ticket!=self.load || !matches!(s.phase,
            OutputPhase::Loading | OutputPhase::Ready | OutputPhase::Stopped | OutputPhase::Failed(_)))
        {return Err(TrackingError::InvalidSession);}
        if let Some(old)=self.last {
            if s.ticket.revision()<old.ticket.revision() || s.confirmed_frames<old.confirmed_frames
                || s.sample_rate!=Some(old.sample_rate)
            {return Err(TrackingError::Protocol);}
        }
        if s.sample_rate.is_none() && (self.writer.is_some() || s.confirmed_frames!=0) {
            return Err(TrackingError::Protocol);
        }
        Ok(())
    }

    fn open(&mut self,rate:u32)->Result<(),TrackingError> {
        let s=self.session.take().ok_or(TrackingError::Protocol)?;
        let path=self.path.take().ok_or(TrackingError::Protocol)?;
        let session=FrameSession {account:s.account,id:s.id,track:s.track.key().clone(),
            duration_ms:s.track.duration_ms() as i64,load:s.load,sample_rate:rate};
        let w=match &self.lease {Some(l)=>FrameWriter::spawn_managed(l.clone(),session),None=>FrameWriter::spawn(path,session)}
            .map_err(|_|TrackingError::Storage)?;
        self.writer=Some(w);
        Ok(())
    }
}

fn validate_committed(p:FrameProgress,load:akula_music::playback::Ticket,s:Snapshot,rate:u32)->Result<(),TrackingError> {
    if p.owner!=load.owner().get() || p.generation!=load.session()
        || p.sample_rate!=rate || p.revision>s.ticket.revision()
        || p.confirmed_frames>s.confirmed_frames
    { return Err(TrackingError::Protocol); }
    Ok(())
}

fn matches_final(p:FrameProgress,r:FrameReceipt,outcome:StoredOutcome)->bool {
    p.owner==r.ticket.owner().get() && p.generation==r.ticket.session()
        && p.revision==r.ticket.revision() && p.sample_rate==r.sample_rate
        && p.confirmed_frames==r.confirmed_frames && p.outcome==Some(outcome)
}
