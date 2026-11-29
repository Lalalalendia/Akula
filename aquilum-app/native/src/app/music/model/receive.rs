use super::{Model,Notice,Selected};
use akula_music_wasapi_lab::external::MAX_SESSIONS;
use akula_music_wasapi_lab::external::worker::{Operation,Reply,Response};

impl Model {
    /// One status read after a control, never repeat the control. Missing,
    /// mismatched or failed replies cannot authorize another target.
    pub(in super::super) fn receive(&mut self,reply:Reply)->Result<Option<Operation>,()> {
        let (expected,op)=self.pending.take().ok_or(())?;
        if expected!=reply.request {return Err(());}
        let response=match reply.result {
            Ok(r)=>r,
            Err(_)=>{self.listing=None;self.selected=None;self.stop_observing();self.notice=Notice::RequestFailed;return Ok(None);}
        };
        match (op,response) {
            (Operation::List,Response::Listed{listing,names}) if listing==expected && names.len()<=MAX_SESSIONS=>{
                self.listing=Some((listing,names)); self.notice=Notice::Ready;
            }
            (Operation::Select{..},Response::Selected{selection,status}) if selection==expected=>{
                self.selected=Some(Selected{token:selection,status,approved:false});
            }
            (Operation::Status{selection},Response::Status(status))=>{
                let s=self.selected.as_mut().filter(|s|s.token==selection).ok_or(())?;
                if s.status.source!=status.source {
                    self.listing=None;self.selected=None;self.stop_observing();self.notice=Notice::RequestFailed;
                } else {s.status=status;}
            }
            (Operation::Control{selection,..},Response::Accepted(accepted))=>{
                if self.selected.as_ref().is_none_or(|s|s.token!=selection) {return Err(());}
                self.notice=if accepted {Notice::Accepted} else {Notice::Rejected};
                return Ok(Some(Operation::Status{selection}));
            }
            _=>return Err(()),
        }
        Ok(None)
    }
}
