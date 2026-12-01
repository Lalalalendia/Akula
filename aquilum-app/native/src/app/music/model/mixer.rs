//! Volume has independent consent, revisions and failure state. Never derive
//! its identity from the currently displayed media track or app label.
use akula_music::{external::worker::{Token,Response,Fault},volume::{Status,MAX_SESSIONS,channel::{Command,Answer,Row}}};

pub(in super::super) struct Selected {
    pub(in super::super) token:Token,
    pub(in super::super) row:Row,
    pub(in super::super) status:Status,
    pub(in super::super) approved:bool,
}
#[derive(Default)]
pub(in super::super) struct State {
    pub(in super::super) listing:Option<(Token,Vec<Row>)>,
    pub(in super::super) selected:Option<Selected>,
    pub(in super::super) failed:bool,
    candidate:Option<Row>,
}
impl State {
    pub(super) fn permits(&self,command:Command<Token>)->bool {
        match command {
            Command::List|Command::Clear=>true,
            Command::Select{listing,index}=>self.listing.as_ref().is_some_and(|(token,rows)|
                *token==listing && rows.get(usize::from(index)).is_some_and(|r|r.status.is_some())),
            Command::Confirm{selection}=>self.selected.as_ref().is_some_and(|s|s.token==selection && !s.approved),
            Command::Status{selection}|Command::Set{selection,..}=>self.selected.as_ref().is_some_and(|s|s.token==selection && s.approved),
        }
    }
    pub(super) fn begin(&mut self,command:Command<Token>){
        self.failed=false;
        match command {
            Command::List|Command::Clear=>*self=Self::default(),
            Command::Select{index,..}=>{
                self.selected=None;
                self.candidate=self.listing.as_ref().and_then(|(_,rows)|rows.get(usize::from(index))).cloned();
            }
            _=>{},
        }
    }
    pub(super) fn receive(&mut self,request:Token,command:Command<Token>,result:Result<Response,Fault>)->Result<(),()> {
        let answer=match result{
            Ok(Response::Mixer(answer))=>answer,
            Err(_)=>Answer::Unavailable,
            _=>return Err(()),
        };
        match (command,answer){
            (_,Answer::Unavailable)=>{*self=Self{failed:true,..Self::default()};}
            (Command::List,Answer::Listed(rows)) if rows.len()<=MAX_SESSIONS=>self.listing=Some((request,rows)),
            (Command::Select{..},Answer::Selected(status))=>{
                let row=self.candidate.take().ok_or(())?;
                self.selected=Some(Selected{token:request,row,status,approved:false});
            }
            (Command::Confirm{selection},Answer::Confirmed(status))=>{
                let s=self.selected.as_mut().filter(|s|s.token==selection && !s.approved).ok_or(())?;
                s.status=status;s.approved=true;
            }
            (Command::Status{selection},Answer::Status(status))|
            (Command::Set{selection,..},Answer::Applied(status))=>{
                let s=self.selected.as_mut().filter(|s|s.token==selection && s.approved).ok_or(())?;
                s.status=status;
            }
            (Command::Clear,Answer::Cleared)=>*self=Self::default(),
            _=>return Err(()),
        }
        Ok(())
    }
}
