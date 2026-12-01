use super::{Backend, Fault, Operation, Response, Token};
use crate::external::{MAX_SESSIONS, ProbeError};
pub(super) struct Actor<B> {
    backend:B, mixer:super::mixer::Mixer,
    listing:Option<(Token,usize)>,
    selection:Option<Token>,
}
impl<B:Backend> Actor<B> {
    pub(super) fn new(backend:B)->Self {Self{backend,mixer:Default::default(),listing:None,selection:None}}
    pub(super) fn clear(&mut self){self.selection=None;self.backend.clear();}
    fn require(&self,token:Token)->Result<(),Fault>{
        if self.selection!=Some(token){return Err(Fault::Stale)} Ok(())
    }
    pub(super) fn execute(&mut self,request:Token,op:Operation)->Result<Response,Fault>{
        match op {
            Operation::Mixer(command)=>Ok(Response::Mixer(self.mixer.execute(&mut self.backend,request,command))),
            Operation::List=>{
                self.clear();self.listing=None;
                let names=self.backend.list()?;
                if names.len()>MAX_SESSIONS{return Err(ProbeError::TooManySessions.into())}
                self.listing=Some((request,names.len()));
                Ok(Response::Listed{listing:request,names})
            }
            Operation::Select{listing,index}=>{
                let Some((token,len))=self.listing else{return Err(Fault::Stale)};
                if token!=listing{return Err(Fault::Stale)}
                self.clear();
                if index>=len{return Err(ProbeError::InvalidSelection.into())}
                match self.backend.select(index){
                    Ok(status)=>{self.selection=Some(request);Ok(Response::Selected{selection:request,status})}
                    Err(e)=>{self.clear();Err(e)}
                }
            }
            Operation::Confirm{selection}=>self.require(selection).map(|()|Response::Confirmed),
            Operation::Status{selection}=>{
                self.require(selection)?;
                let result=self.backend.status().map(Response::Status);
                if result.is_err(){self.clear();}
                result
            }
            Operation::Control{selection,command}=>{
                self.require(selection)?;
                let result=self.backend.control(command).map(Response::Accepted);
                if result.is_err(){self.clear();}
                result
            }
            Operation::Clear{selection}=>{
                self.require(selection)?;self.clear();Ok(Response::Cleared)
            }
        }
    }
}
