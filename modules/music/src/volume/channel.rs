//! Independent, revision-scoped mixer protocol. No GSMTC label is a target.
use super::{Request,Status,MAX_SESSIONS};

#[derive(Clone,Debug,Eq,PartialEq)]
pub struct Row {
    pub label:String,
    pub pid:Option<u32>,
    pub status:Option<Status>,
}

#[derive(Clone,Copy,Debug,Eq,PartialEq)]
pub enum Command<R> {
    List,
    Select{listing:R,index:u8},
    Confirm{selection:R},
    Status{selection:R},
    Set{selection:R,request:Request},
    Clear,
}
impl<R:Copy> Command<R> {
    pub fn map<T>(self,f:impl FnOnce(R)->T)->Command<T> {
        match self {
            Self::List=>Command::List,
            Self::Select{listing,index}=>Command::Select{listing:f(listing),index},
            Self::Confirm{selection}=>Command::Confirm{selection:f(selection)},
            Self::Status{selection}=>Command::Status{selection:f(selection)},
            Self::Set{selection,request}=>Command::Set{selection:f(selection),request},
            Self::Clear=>Command::Clear,
        }
    }
}

#[derive(Clone,Copy,Debug,Eq,PartialEq)]
pub enum Action {List,Select(u8),Confirm,Status,Set(Request),Clear}
#[derive(Clone,Debug,Eq,PartialEq)]
pub enum Answer {
    Listed(Vec<Row>),
    Selected(Status),
    Confirmed(Status),
    Status(Status),
    Applied(Status),
    Cleared,
    Unavailable,
}

pub trait Backend {
    /// One synchronous action on the existing supervised owner thread.
    /// No implicit retry, even after an uncertain write.
    fn action(&mut self,action:Action)->Answer;
}

mod gate;
pub use gate::Gate;
