//! One UI-facing contract. A bound candidate never falls back to in-process control.
use akula_music_wasapi_lab::external::worker::{ExternalWorker, Operation, Phase, Reply, Token, WorkerError};
use akula_music_wasapi_lab::external::worker::HelperWorker;

pub(in super::super) enum Worker {
    Native(ExternalWorker),
    Helper(HelperWorker),
}
impl From<ExternalWorker> for Worker { fn from(worker: ExternalWorker) -> Self { Self::Native(worker) } }
impl From<HelperWorker> for Worker { fn from(worker: HelperWorker) -> Self { Self::Helper(worker) } }
impl Worker {
    pub(super) fn start() -> Result<Self, ()> {
        match crate::music_helper_admission::start_candidate() {
            Some(result) => result.map(Self::Helper),
            None => ExternalWorker::start_native().map(Self::Native).map_err(|_| ()),
        }
    }
    pub(super) fn phase(&self) -> Phase {
        match self { Self::Native(w) => w.phase(), Self::Helper(w) => w.phase() }
    }
    pub(super) fn submit(&mut self, op: Operation) -> Result<Token, WorkerError> {
        match self { Self::Native(w) => w.submit(op), Self::Helper(w) => w.submit(op) }
    }
    pub(super) fn poll(&mut self) -> Result<Option<Reply>, WorkerError> {
        match self { Self::Native(w) => w.poll(), Self::Helper(w) => w.poll() }
    }
    pub(super) fn stop(&mut self) {
        match self { Self::Native(w) => w.stop(), Self::Helper(w) => w.stop() }
    }
}
