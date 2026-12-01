use super::{Page,Reply,Snapshot};

impl Page {
    /// Only a positive send acknowledgement admits one follow-up read.
    /// No account mutation can be constructed by a reply, even after errors.
    pub(super) fn complete(&mut self,reply:Result<Reply,()>)->bool {
        let sending=std::mem::take(&mut self.sending);
        self.message=match reply {
            Ok(Reply::Scan{window,controls}) if !sending=>{
                let key=if controls.is_empty(){"musicCollection.empty"}else{"musicCollection.choose"};
                self.snapshot=Some(Snapshot{window,controls});key
            }
            Ok(Reply::Sent) if sending=>{
                self.last_sent=true;
                self.message="musicCollection.sent";
                return true;
            }
            Ok(Reply::Error{code})=>match code.as_str(){
                "window"=>"musicCollection.window",
                "signature"=>"musicCollection.signature",
                "too_many"=>"musicCollection.tooMany",
                "stale"=>"musicCollection.stale",
                _=>"musicCollection.failed",
            },
            _=>"musicCollection.failed",
        };
        false
    }
}
