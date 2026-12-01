use super::{Revision,Token,WorkerError};
use crate::volume::channel::{Command,Answer};

pub(super) fn revision(pair:Option<(Token,Revision)>,token:Token)->Result<Revision,WorkerError>{
    pair.filter(|(t,_)|*t==token).map(|(_,r)|r).ok_or(WorkerError::Protocol)
}

#[derive(Default)]
pub(super) struct Link {
    listing:Option<(Token,Revision)>,
    selected:Option<(Token,Revision)>,
}
impl Link {
    pub(super) fn clear(&mut self){*self=Self::default();}
    pub(super) fn translate(&mut self,command:Command<Token>)->Result<Command<Revision>,WorkerError>{
        let result=match command {
            Command::List=>{self.clear();Ok(Command::List)}
            Command::Select{listing,index}=>{
                self.selected=None;
                revision(self.listing,listing).map(|listing|Command::Select{listing,index})
            }
            Command::Confirm{selection}=>revision(self.selected,selection).map(|selection|Command::Confirm{selection}),
            Command::Status{selection}=>revision(self.selected,selection).map(|selection|Command::Status{selection}),
            Command::Set{selection,request}=>revision(self.selected,selection).map(|selection|Command::Set{selection,request}),
            Command::Clear=>{self.clear();Ok(Command::Clear)}
        };
        if result.is_err(){self.clear();}
        result
    }
    pub(super) fn complete(&mut self,request:Token,command:Command<Token>,revision:Revision,answer:Answer)->Answer{
        match (command,&answer){
            (Command::List,Answer::Listed(_))=>self.listing=Some((request,revision)),
            (Command::Select{..},Answer::Selected(_))=>self.selected=Some((request,revision)),
            (_,Answer::Unavailable)|(Command::Clear,Answer::Cleared)=>self.clear(),
            _=>{},
        }
        answer
    }
}
