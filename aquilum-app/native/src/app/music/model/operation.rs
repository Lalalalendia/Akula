use super::{Model,Intent,Notice};
use akula_music::external::{Control,seek_ticks,worker::Operation};

impl Model {
    pub(in super::super) fn can_reconnect(&self)->bool {
        !self.ready && self.pending.is_none() && !self.observing && !self.history.busy()
            && !self.maintenance.locked() && !self.browser.active()
            && matches!(self.notice,Notice::Unavailable|Notice::TimedOut)
    }

    pub(in super::super) fn operation(&self, intent:Intent)->Option<Operation> {
        if !self.idle() {return None;}
        match intent {
            Intent::List=>Some(Operation::List), Intent::Mixer(command)=>self.mixer.permits(command).then_some(Operation::Mixer(command)),
            Intent::Select(listing,index)=>{
                let (token,names)=self.listing.as_ref()?;
                (*token==listing && index<names.len()).then_some(Operation::Select{listing,index})
            }
            Intent::Confirm(selection)=>self.selected.as_ref().filter(|s|s.token==selection && !s.approved).map(|_|Operation::Confirm{selection}),
            Intent::Show(_) | Intent::Reconnect | Intent::Observe(..) | Intent::Persist(_) | Intent::Report(_) | Intent::Maintenance(_) | Intent::Browse(_)=>None,
            Intent::Status(selection)=>{
                (self.selected.as_ref()?.token==selection).then_some(Operation::Status{selection})
            }
            Intent::Control(selection,command)=>{
                let s=self.selected.as_ref()?;
                if !s.approved || s.token!=selection || !s.status.permits(command) {return None;}
                if let Control::SeekMs(ms)=command {
                    seek_ticks(ms,s.status.min_seek_ticks,s.status.max_seek_ticks).ok()?;
                }
                Some(Operation::Control{selection,command})
            }
        }
    }
}
