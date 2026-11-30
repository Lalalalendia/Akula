//! One UI-facing worker contract for the native preview and bound debug candidate.
use akula_music_wasapi_lab::external::worker::{ExternalWorker, Operation, Phase, Reply, Token, WorkerError};
#[cfg(any(test,debug_assertions))] use akula_music_wasapi_lab::external::worker::HelperWorker;

pub(in super::super) enum Worker {
    Native(ExternalWorker),
    #[cfg(any(test,debug_assertions))] Helper(HelperWorker),
}
impl From<ExternalWorker> for Worker { fn from(worker: ExternalWorker) -> Self { Self::Native(worker) } }
#[cfg(any(test,debug_assertions))]
impl From<HelperWorker> for Worker { fn from(worker: HelperWorker) -> Self { Self::Helper(worker) } }
impl Worker {
    pub(super) fn start()->Result<Self,WorkerError>{ #[cfg(all(debug_assertions,not(test)))] if let Some(result)=crate::music_candidate::start_bound(){return result.map(Self::from);} ExternalWorker::start_native().map(Self::from) }
    pub(super) fn phase(&self) -> Phase {
        match self { Self::Native(w) => w.phase(), #[cfg(any(test,debug_assertions))] Self::Helper(w) => w.phase() }
    }
    pub(super) fn submit(&mut self, op: Operation) -> Result<Token, WorkerError> {
        match self { Self::Native(w) => w.submit(op), #[cfg(any(test,debug_assertions))] Self::Helper(w) => w.submit(op) }
    }
    pub(super) fn poll(&mut self) -> Result<Option<Reply>, WorkerError> {
        match self { Self::Native(w) => w.poll(), #[cfg(any(test,debug_assertions))] Self::Helper(w) => w.poll() }
    }
    pub(super) fn stop(&mut self) {
        match self { Self::Native(w) => w.stop(), #[cfg(any(test,debug_assertions))] Self::Helper(w) => w.stop() }
    }
}
