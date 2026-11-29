//! One UI-facing worker contract; the helper variant is exercised by native UI tests.
//! Runtime selection is gated until release-bound helper custody is accepted.
use akula_music_wasapi_lab::external::worker::{ExternalWorker, Operation, Phase, Reply, Token, WorkerError};
#[cfg(test)] use akula_music_wasapi_lab::external::worker::HelperWorker;

pub(in super::super) enum Worker {
    Native(ExternalWorker),
    #[cfg(test)] Helper(HelperWorker),
}
impl From<ExternalWorker> for Worker { fn from(worker: ExternalWorker) -> Self { Self::Native(worker) } }
#[cfg(test)]
impl From<HelperWorker> for Worker { fn from(worker: HelperWorker) -> Self { Self::Helper(worker) } }
impl Worker {
    pub(super) fn phase(&self) -> Phase {
        match self { Self::Native(w) => w.phase(), #[cfg(test)] Self::Helper(w) => w.phase() }
    }
    pub(super) fn submit(&mut self, op: Operation) -> Result<Token, WorkerError> {
        match self { Self::Native(w) => w.submit(op), #[cfg(test)] Self::Helper(w) => w.submit(op) }
    }
    pub(super) fn poll(&mut self) -> Result<Option<Reply>, WorkerError> {
        match self { Self::Native(w) => w.poll(), #[cfg(test)] Self::Helper(w) => w.poll() }
    }
    pub(super) fn stop(&mut self) {
        match self { Self::Native(w) => w.stop(), #[cfg(test)] Self::Helper(w) => w.stop() }
    }
}
