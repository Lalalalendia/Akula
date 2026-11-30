use super::{ReportReader,ReaderError};
use super::super::{Report,ReportError,read_report,dashboard::{Dashboard,read_dashboard}};
use crate::valid_text;
use std::{path::{Path,PathBuf},sync::mpsc,thread};

mod lease; mod history; mod browser; use lease::Lease; pub use browser::{HistoryReply,HistoryTask};

impl ReportReader<Report> {
    /// Opening a reader does not access the filesystem or create history.
    /// Intended for isolated storage clients; no process-wide admission.
    pub fn spawn(directory:PathBuf,scope:String)->Result<Self,ReaderError> {
        Self::spawn_inner(directory,scope,None,read_report)
    }

    /// The UI uses one process-wide report reader. Closing a dialog does
    /// not release this lease until any detached in-flight query ends.
    pub fn spawn_exclusive(directory:PathBuf,scope:String)->Result<Self,ReaderError> {
        valid_text(&scope,128).map_err(|_|ReaderError::InvalidScope)?;
        Self::spawn_inner(directory,scope,Some(Lease::acquire()?),read_report)
    }

}
impl ReportReader<Dashboard> {
    pub fn spawn_exclusive_dashboard(directory:PathBuf,scope:String)->Result<Self,ReaderError> {
        valid_text(&scope,128).map_err(|_|ReaderError::InvalidScope)?;
        Self::spawn_inner(directory,scope,Some(Lease::acquire()?),read_dashboard)
    }
}
impl<T:Send+'static,Q:Send+'static> ReportReader<T,Q> {
    fn spawn_inner(directory:PathBuf,scope:String,lease:Option<Lease>,read:fn(&Path,&str,Q)->Result<T,ReportError>)->Result<Self,ReaderError> {
        valid_text(&scope,128).map_err(|_|ReaderError::InvalidScope)?;
        let (send,requests)=mpsc::sync_channel(1);
        let (reply,receive)=mpsc::sync_channel(1);
        let handle=thread::Builder::new().name("akula-external-report".into())
            .spawn(move|| {
                let _lease=lease;
                for request in requests {
                    if reply.send(read(&directory,&scope,request)).is_err(){break;}
                }
            }).map_err(|_|ReaderError::Spawn)?;
        Ok(Self{send:Some(send),receive,pending:false,handle:Some(handle)})
    }
}
