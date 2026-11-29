//! Host authorization is deliberately separate from Windows session identity.
use akula_music_wasapi_lab::external::{Control, MediaStatus, MAX_SESSIONS, seek_ticks, observation::Observer};
use akula_music_wasapi_lab::external::worker::{Operation, Reply, Response, Token};

#[derive(Clone,Copy,Debug,Eq,PartialEq)]
pub(super) enum Intent {
    List,
    Select(Token,usize),
    Confirm(Token),
    Observe(Token,bool),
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
    pub(super) observation:Observer,
}

impl Model {
    pub(super) fn idle(&self)->bool { self.ready && self.pending.is_none() }

    pub(super) fn operation(&self, intent:Intent)->Option<Operation> {
        if !self.idle() {return None;}
        match intent {
            Intent::List=>Some(Operation::List),
            Intent::Select(listing,index)=>{
                let (token,names)=self.listing.as_ref()?;
                (*token==listing && index<names.len()).then_some(Operation::Select{listing,index})
            }
            Intent::Confirm(_) | Intent::Observe(..)=>None,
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

    pub(super) fn confirm(&mut self,token:Token)->bool {
        if !self.idle() {return false;}
        if let Some(s)=self.selected.as_mut() && s.token==token && !s.approved {
            s.approved=true;return true;
        }
        false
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

    /// One status read after a control, never repeat the control. Missing,
    /// mismatched or failed replies cannot authorize another target.
    pub(super) fn receive(&mut self,reply:Reply)->Result<Option<Operation>,()> {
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

    pub(super) fn fail(&mut self,notice:Notice) {
        self.stop_observing();
        let observation=std::mem::take(&mut self.observation);
        *self=Self{notice,observation,observation_used:self.observation_used,..Self::default()};
    }
}
