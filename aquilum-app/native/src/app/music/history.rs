//! Local opt-in persistence, one unacknowledged receipt at a time.
use akula_music_storage::external::{Observation,writer::{ExternalWriter,OwnedObservation,State,WriterError}};
use akula_music::external::MediaStatus;
use std::{path::PathBuf,time::{Duration,Instant,SystemTime,UNIX_EPOCH}};

const CHECK:Duration=Duration::from_millis(100);
#[derive(Clone,Copy,Debug,Default,Eq,PartialEq)]
pub(super) enum Phase {#[default] Unavailable,Idle,Opening,Recording,Draining,Saved,Failed}
#[derive(Clone,Copy,Debug,Default,Eq,PartialEq)]
pub(super) struct View {pub(super) phase:Phase,pub(super) admitted:i64,pub(super) committed:i64}
impl View {
    pub(super) fn busy(self)->bool {matches!(self.phase,Phase::Opening|Phase::Recording|Phase::Draining)}
    pub(super) fn can_start(self)->bool {matches!(self.phase,Phase::Idle|Phase::Saved|Phase::Failed)}
}

#[derive(Default)]
pub(super) struct History {
    directory:Option<PathBuf>,
    writer:Option<ExternalWriter>,
    pending:Option<OwnedObservation>,
    view:View,
    due:Option<Instant>,
    stopping:bool,
    failed:bool,
}
impl History {
    pub(super) fn configure(&mut self,dir:PathBuf) {
        self.directory=Some(dir);self.view.phase=Phase::Idle;
    }
    pub(super) fn view(&self)->View {self.view}
    pub(super) fn deadline(&self)->Option<Instant> {self.due}
    pub(super) fn busy(&self)->bool {self.writer.is_some()}
    pub(super) fn can_sample(&self)->bool {
        self.writer.is_none() || self.ready_for_idle()
    }
    pub(super) fn start(&mut self,now:Instant)->bool {
        let Some(dir)=self.directory.clone() else{return false;};
        if self.busy(){return false;}
        self.view=View{phase:Phase::Opening,..View::default()};
        self.stopping=false;self.failed=false;self.pending=None;
        match ExternalWriter::spawn(dir,"local".into()) {
            Ok(w)=>{self.writer=Some(w);self.due=Some(now);true}
            Err(_)=>{self.view.phase=Phase::Failed;false}
        }
    }

    pub(super) fn capture(&mut self,status:&MediaStatus,ms:u64,now:Instant) {
        if self.view.phase!=Phase::Recording || ms==0{return;}
        if !self.can_sample(){self.abort(now);return;}
        let receipt=(|| {
            let at=i64::try_from(SystemTime::now().duration_since(UNIX_EPOCH).ok()?.as_millis()).ok()?;
            OwnedObservation::new(Observation{
                seq:self.view.admitted.checked_add(1)?,observed_at_ms:at,estimated_ms:i64::try_from(ms).ok()?,
                source:&status.source,title:&status.title,artist:&status.artist,album:&status.album,
            }).ok()
        })();
        if let Some(r)=receipt {self.pending=Some(r);self.due=Some(now);}
        else {self.abort(now);}
    }
    pub(super) fn stop(&mut self,now:Instant) {
        if !self.busy() || self.stopping{return;}
        self.stopping=true;self.view.phase=Phase::Draining;self.due=Some(now);
    }
    fn abort(&mut self,now:Instant) {
        self.failed=true;self.pending=None;
        self.stop(now);self.due=Some(now);
    }
    fn finish(&mut self,ok:bool) {
        self.writer=None;self.pending=None;self.due=None;
        self.view.phase=if ok {Phase::Saved}else{Phase::Failed};
    }

    fn ready_for_idle(&self)->bool {
        self.view.phase==Phase::Recording && self.pending.is_none() && self.view.admitted==self.view.committed
    }
    fn clean_stop(&self)->bool {
        self.stopping && !self.failed && self.pending.is_none() && self.view.committed==self.view.admitted
    }

    pub(super) fn poll(&mut self,now:Instant) {
        if self.due.is_none_or(|at|now<at){return;}
        let Some(w)=self.writer.as_mut() else {self.due=None;return;};
        match w.state() {
            Some(State::Ready(prefix))=>{
                self.view.committed=prefix.seq;
                if !self.stopping {self.view.phase=Phase::Recording;}
                if let Some(r)=&self.pending {
                    match w.try_append(r) {
                        Ok(())=>{self.pending=None;self.view.admitted+=1;}
                        Err(WriterError::Busy|WriterError::Full|WriterError::NotReady)=>{},
                        Err(_)=>{self.pending=None;self.failed=true;self.stopping=true;self.view.phase=Phase::Draining;}
                    }
                }
                if self.stopping && self.pending.is_none(){w.close();}
            }
            Some(State::Opening)=>{if self.stopping && self.pending.is_none(){w.close();}}
            Some(State::Closed(prefix))=>{
                self.view.committed=prefix.seq;
                let ok=self.clean_stop();
                self.finish(ok);return;
            }
            Some(State::Failed(prefix,_))=>{self.view.committed=prefix.seq;self.finish(false);return;}
            None=>{},
        }
        // A panic does not publish a terminal state. Detect without joining a live thread.
        if w.join_finished().is_err(){self.finish(false);return;}
        self.due=if self.ready_for_idle(){None}else{Some(now+CHECK)};
    }
}
