use super::{Control,MediaStatus,ProbeError};
use std::sync::atomic::{AtomicU64, Ordering};
pub mod helper;

/// Opaque token scoped to one worker lifetime and one request.
#[derive(Clone,Copy,Debug,Eq,PartialEq)]
pub struct Token { owner:u64, request:u64 }

static NEXT_OWNER: AtomicU64 = AtomicU64::new(1);
/// Connection-local issuer; callers cannot fabricate another issuer's tokens.
pub struct Scope(u64);
impl Scope {
    pub fn new() -> Result<Self, WorkerError> {
        loop {
            let current = NEXT_OWNER.load(Ordering::Acquire);
            let next = current.checked_add(1).ok_or(WorkerError::Exhausted)?;
            if NEXT_OWNER.compare_exchange_weak(current, next, Ordering::AcqRel, Ordering::Acquire).is_ok() { return Ok(Self(current)); }
        }
    }
    pub fn token(&self, request:u64) -> Token { Token { owner:self.0, request } }
}
#[derive(Clone,Copy,Debug,Eq,PartialEq)]
pub enum Phase {Opening,Ready,Failed,Closed}
#[derive(Clone,Copy,Debug,Eq,PartialEq)]
pub enum WorkerError {Busy,NotReady,Closed,Exhausted,Spawn,Panicked,Protocol}

#[derive(Clone,Copy,Debug,Eq,PartialEq)]
pub enum Operation {
    List,
    Select { listing:Token, index:usize },
    Confirm { selection:Token },
    Status { selection:Token },
    Control { selection:Token, command:Control },
    Clear { selection:Token },
}

#[derive(Clone,Debug,Eq,PartialEq)]
pub enum Response {
    Listed { listing:Token, names:Vec<String> },
    Selected { selection:Token, status:MediaStatus },
    Confirmed,
    Status(MediaStatus),
    Accepted(bool),
    Cleared,
}
#[derive(Clone,Copy,Debug,Eq,PartialEq)]
pub enum Fault {
    Contract(ProbeError),
    Native,
    Stale,
}
impl From<ProbeError> for Fault {
    fn from(e:ProbeError)->Self {Self::Contract(e)}
}

#[derive(Debug,Eq,PartialEq)]
pub struct Reply {
    pub request:Token,
    pub result:Result<Response,Fault>,
}

/// Backend is created and disposed on its own thread; it need not be Send.
/// Only an exact explicitly selected native session can receive controls.
pub trait Backend {
    fn list(&mut self)->Result<Vec<String>,Fault>;
    fn select(&mut self,index:usize)->Result<MediaStatus,Fault>;
    fn status(&mut self)->Result<MediaStatus,Fault>;
    fn control(&mut self,command:Control)->Result<bool,Fault>;
    fn clear(&mut self);
}
