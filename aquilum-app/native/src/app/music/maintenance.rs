//! Explicit, one-shot deletion of saved local estimates.
use super::model::{Model,Notice};
use akula_music_storage::external::writer::{Failure,maintenance::{ClearError,ClearReceipt,ClearTask,TaskError}};
use std::{path::PathBuf,time::{Duration,Instant}};

const POLL:Duration=Duration::from_millis(100);
#[derive(Clone,Copy,Debug,Eq,PartialEq)]
pub(super) enum Request {Arm,Cancel(u64),Confirm(u64)}
#[derive(Clone,Copy,Debug,Default,Eq,PartialEq)]
pub(super) enum View {
    #[default] Unavailable,Idle,Confirm(u64),Running,Done(ClearReceipt),Busy,Failed,
}
impl View {
    pub(super) fn locked(self)->bool {matches!(self,Self::Confirm(_)|Self::Running)}
    pub(super) fn running(self)->bool {self==Self::Running}
}
pub(super) fn can_arm(model:&Model)->bool {
    model.maintenance!=View::Unavailable && !model.maintenance.locked()
        && !model.observing && !model.history.busy() && model.pending.is_none()
        && model.notice!=Notice::Opening
}

#[derive(Default)]
pub(super) struct Maintenance {
    directory:Option<PathBuf>,
    view:View,
    generation:u64,
    task:Option<ClearTask>,
    due:Option<Instant>,
}
impl Maintenance {
    pub(super) fn configure(&mut self,directory:PathBuf) {
        self.directory=Some(directory);self.view=View::Idle;
    }
    pub(super) fn directory(&self)->Option<&PathBuf> {self.directory.as_ref()}
    pub(super) fn view(&self)->View {self.view}
    pub(super) fn deadline(&self)->Option<Instant> {self.due}
    pub(super) fn action(&mut self,request:Request,allowed:bool,now:Instant)->bool {
        match request {
            Request::Arm if allowed && !self.view.locked() && self.directory.is_some()=>{
                let Some(next)=self.generation.checked_add(1) else {self.view=View::Failed;return true;};
                self.generation=next;self.view=View::Confirm(next);true
            }
            Request::Cancel(token) if self.view==View::Confirm(token)=>{
                self.view=View::Idle;true
            }
            Request::Confirm(token) if allowed && self.view==View::Confirm(token)=>{
                let Some(dir)=self.directory.clone() else{return false;};
                match ClearTask::spawn(dir,"local".into()) {
                    Ok(task)=>{self.task=Some(task);self.view=View::Running;self.due=Some(now);}
                    Err(TaskError::Busy)=>self.view=View::Busy,
                    Err(_)=>self.view=View::Failed,
                }
                true
            }
            _=>false,
        }
    }

    pub(super) fn poll(&mut self,now:Instant)->bool {
        if self.due.is_none_or(|due|now<due){return false;}
        self.view=match self.task.as_mut().map(ClearTask::poll) {
            Some(Ok(None))=>{self.due=Some(now+POLL);return false;}
            Some(Ok(Some(Ok(receipt))))=>View::Done(receipt),
            Some(Ok(Some(Err(ClearError::Owner(Failure::Busy)))))=>View::Busy,
            _=>View::Failed,
        };
        self.task=None;self.due=None;true
    }
}
