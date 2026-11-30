//! Host authorization is deliberately separate from Windows session identity.
use akula_music::external::{Control, MediaStatus, seek_ticks, observation::Observer}; use super::{history::View,reports::{Request,View as ReportView},maintenance::{Request as ClearRequest,View as ClearView},browse::{Request as BrowseRequest,View as BrowseView}};
use akula_music::external::worker::{Operation, Token};
mod receive;

#[derive(Clone,Copy,Debug,Eq,PartialEq)]
pub(super) enum Intent {
    List,
    Reconnect,
    Select(Token,usize),
    Confirm(Token),
    Observe(Token,bool), Persist(Token), Report(Request), Maintenance(ClearRequest), Browse(BrowseRequest),
    Status(Token),
    Control(Token,Control),
}

#[derive(Clone,Copy,Debug,Default,Eq,PartialEq)]
pub(super) enum Notice {
    #[default] Opening,
    Ready,
    Accepted,
    Rejected,
    RequestFailed,
    Unavailable,
    TimedOut,
}
impl Notice {
    pub(super) fn key(self)->&'static str {
        match self {
            Self::Opening=>"musicPreview.opening", Self::Ready=>"musicPreview.ready",
            Self::Accepted=>"musicPreview.accepted", Self::Rejected=>"musicPreview.rejected",
            Self::RequestFailed=>"musicPreview.requestFailed",
            Self::Unavailable=>"musicPreview.unavailable", Self::TimedOut=>"musicPreview.timedOut",
        }
    }
}

pub(super) struct Selected {
    pub(super) token:Token,
    pub(super) status:MediaStatus,
    pub(super) approved:bool,
}

#[derive(Default)]
pub(super) struct Model {
    pub(super) ready:bool,
    pub(super) listing:Option<(Token,Vec<String>)>,
    pub(super) selected:Option<Selected>,
    pub(super) pending:Option<(Token,Operation)>,
    pub(super) notice:Notice,
    pub(super) observing:bool,
    pub(super) observation_used:bool,
    pub(super) observation:Observer, pub(super) history:View, pub(super) report:ReportView, pub(super) maintenance:ClearView, pub(super) browser:BrowseView,
}

impl Model {
    pub(super) fn idle(&self)->bool { self.ready && self.pending.is_none() }
    pub(super) fn can_reconnect(&self)->bool {
        !self.ready && self.pending.is_none() && !self.observing && !self.history.busy()
            && !self.maintenance.locked() && !self.browser.active()
            && matches!(self.notice,Notice::Unavailable|Notice::TimedOut)
    }

    pub(super) fn operation(&self, intent:Intent)->Option<Operation> {
        if !self.idle() {return None;}
        match intent {
            Intent::List=>Some(Operation::List),
            Intent::Select(listing,index)=>{
                let (token,names)=self.listing.as_ref()?;
                (*token==listing && index<names.len()).then_some(Operation::Select{listing,index})
            }
            Intent::Confirm(selection)=>self.selected.as_ref().filter(|s|s.token==selection && !s.approved).map(|_|Operation::Confirm{selection}),
            Intent::Reconnect | Intent::Observe(..) | Intent::Persist(_) | Intent::Report(_) | Intent::Maintenance(_) | Intent::Browse(_)=>None,
            Intent::Status(selection)=>{
                (self.selected.as_ref()?.token==selection).then_some(Operation::Status{selection})
            }
            Intent::Control(selection,command)=>{
                let s=self.selected.as_ref()?;
                if !s.approved || s.token!=selection || !s.status.capabilities.permits(command) {return None;}
                if let Control::SeekMs(ms)=command {
                    seek_ticks(ms,s.status.min_seek_ticks,s.status.max_seek_ticks).ok()?;
                }
                Some(Operation::Control{selection,command})
            }
        }
    }

    fn confirmed(&mut self,token:Token)->Result<(),()> {
        let selected=self.selected.as_mut().filter(|s|s.token==token && !s.approved).ok_or(())?;
        selected.approved=true;
        Ok(())
    }

    pub(super) fn set_observing(&mut self,token:Token,enabled:bool)->bool {
        if self.selected.as_ref().is_none_or(|s|s.token!=token || !s.approved)
            || self.observing==enabled || (enabled && !self.idle()) {return false;}
        self.observing=enabled;
        self.observation_used=true;
        self.observation.break_chain();
        true
    }

    pub(super) fn stop_observing(&mut self) {
        self.observing=false;
        self.observation.break_chain();
    }

    pub(super) fn begin(&mut self,request:Token,op:Operation) {
        if !matches!(op,Operation::Status{..}) {self.observation.break_chain();}
        if matches!(op,Operation::List | Operation::Select{..}) {self.stop_observing();}
        if matches!(op,Operation::List | Operation::Select{..}) {
            self.selected=None;
            if op==Operation::List {self.listing=None;}
        }
        if !matches!(op,Operation::Status{..}) {self.notice=Notice::Ready;}
        self.pending=Some((request,op));
    }

    pub(super) fn fail(&mut self,notice:Notice) {
        self.stop_observing();
        let observation=std::mem::take(&mut self.observation);
        *self=Self{notice,observation,observation_used:self.observation_used,history:self.history,report:self.report.clone(),maintenance:self.maintenance,browser:self.browser.clone(),..Self::default()};
    }
}
