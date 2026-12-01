//! Adapt the portable supervisor to the existing UI worker contract.
//! One pending ticket; independent media and mixer revisions. No platform APIs.
use super::{Fault, Operation, Phase, Reply, Response, Scope, Token, WorkerError}; mod mixer;
use crate::external::ipc::{
    Fault as WireFault, client::{ClientError, Revision},
    supervisor::{AccessError, Answer, Operation as WireOp, Phase as WirePhase, Supervisor},
};

pub struct HelperWorker {
    supervisor: Supervisor,
    scope: Scope,
    pending: Option<(u64, Operation)>,
    listing: Option<(Token, Revision)>,
    selection: Option<(Token, Revision)>, mixer:mixer::Link,
}
impl HelperWorker {
    pub fn new(supervisor: Supervisor) -> Result<Self, WorkerError> {
        Ok(Self { supervisor, scope: Scope::new()?, pending: None, listing: None, selection: None,mixer:Default::default() })
    }
    pub fn phase(&self) -> Phase {
        match self.supervisor.phase() {
            WirePhase::Opening => Phase::Opening,
            WirePhase::Ready => Phase::Ready,
            WirePhase::Closing | WirePhase::Closed => Phase::Closed,
            _ => Phase::Failed,
        }
    }
    pub fn timed_out(&self) -> bool { self.supervisor.phase() == WirePhase::TimedOut }
    pub fn submit(&mut self, operation: Operation) -> Result<Token, WorkerError> {
        if self.pending.is_some() { return Err(WorkerError::Busy); }
        let wire = match operation {
            Operation::List => WireOp::List,
            Operation::Select { listing, index } =>
                WireOp::Select { listing: mixer::revision(self.listing, listing)?, index },
            Operation::Confirm { selection } =>
                WireOp::Confirm { selection: mixer::revision(self.selection, selection)? },
            Operation::Status { selection } =>
                WireOp::Status { selection: mixer::revision(self.selection, selection)? },
            Operation::Control { selection, command } =>
                WireOp::Control { selection: mixer::revision(self.selection, selection)?, command },
            Operation::Clear { selection } =>
                WireOp::Clear { selection: mixer::revision(self.selection, selection)? },
            Operation::Mixer(command)=>WireOp::Mixer(self.mixer.translate(command)?),
        };
        let ticket = self.supervisor.submit(wire).map_err(map_access)?;
        if operation == Operation::List { self.listing = None; }
        if matches!(operation, Operation::List | Operation::Select { .. } | Operation::Clear { .. }) {
            self.selection = None;
        }
        self.pending = Some((ticket, operation));
        Ok(self.scope.token(ticket))
    }
    pub fn poll(&mut self) -> Result<Option<Reply>, WorkerError> {
        let Some(done) = self.supervisor.poll().map_err(map_access)? else { return Ok(None); };
        let Some((ticket, op)) = self.pending.take() else { self.stop(); return Err(WorkerError::Protocol); };
        if done.ticket != ticket { self.stop(); return Err(WorkerError::Protocol); }
        let request = self.scope.token(ticket);
        let result = match done.result {
            Ok(answer) => Ok(match (op, answer) {
                (Operation::List, Answer::Listed(revision, names)) => {
                    self.listing = Some((request, revision)); Response::Listed { listing: request, names }
                }
                (Operation::Select { .. }, Answer::Selected(revision, status)) => {
                    self.selection = Some((request, revision)); Response::Selected { selection: request, status }
                }
                (Operation::Confirm { .. }, Answer::Confirmed) => Response::Confirmed,
                (Operation::Status { .. }, Answer::Status(status)) => Response::Status(status),
                (Operation::Control { .. }, Answer::Accepted(accepted)) => Response::Accepted(accepted),
                (Operation::Clear { .. }, Answer::Cleared) => Response::Cleared,
                (Operation::Mixer(command),Answer::Mixer(revision,answer))=>Response::Mixer(self.mixer.complete(request,command,revision,answer)),
                _ => { self.stop(); return Err(WorkerError::Protocol); }
            }),
            Err(error) => {
                if matches!(op,Operation::Mixer(_)){self.mixer.clear();}else{self.listing=None;self.selection=None;}
                Err(match error {
                    ClientError::Remote(WireFault::Contract(e)) => Fault::Contract(e),
                    ClientError::Remote(WireFault::Stale) | ClientError::Stale | ClientError::Unconfirmed => Fault::Stale,
                    _ => Fault::Native,
                })
            }
        };
        Ok(Some(Reply { request, result }))
    }
    pub fn stop(&mut self) {
        self.listing = None; self.selection = None; self.mixer.clear(); self.pending = None; self.supervisor.stop();
    }
}
fn map_access(e: AccessError) -> WorkerError {
    match e {
        AccessError::Busy => WorkerError::Busy,
        AccessError::NotReady => WorkerError::NotReady,
        AccessError::Closed => WorkerError::Closed,
        AccessError::Exhausted => WorkerError::Exhausted,
        AccessError::Protocol => WorkerError::Protocol,
    }
}
