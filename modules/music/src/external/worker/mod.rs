use super::{Control,MediaStatus,ProbeError};
mod scope; pub use scope::{Scope,Token,Phase,WorkerError};
pub mod helper; mod actor; mod run; mod threaded; pub mod service; pub use threaded::ExternalWorker;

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
