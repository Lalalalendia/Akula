//! The real host uses only the helper; a portable fake worker remains for tests.
use akula_music::external::worker::{Operation, Phase, Reply, Token, WorkerError, helper::HelperWorker};
#[cfg(test)] use akula_music::external::worker::ExternalWorker;

pub(in super::super) enum Worker {
    #[cfg(test)] Native(ExternalWorker),
    Helper(HelperWorker),
}
#[cfg(test)] impl From<ExternalWorker> for Worker { fn from(worker: ExternalWorker) -> Self { Self::Native(worker) } }
impl From<HelperWorker> for Worker { fn from(worker: HelperWorker) -> Self { Self::Helper(worker) } }
#[path = "worker_start.rs"] mod start;
impl Worker {
    pub(super) fn phase(&self) -> Phase {
        match self { #[cfg(test)] Self::Native(w) => w.phase(), Self::Helper(w) => w.phase() }
    }
    pub(super) fn submit(&mut self, op: Operation) -> Result<Token, WorkerError> {
        match self { #[cfg(test)] Self::Native(w) => w.submit(op), Self::Helper(w) => w.submit(op) }
    }
    pub(super) fn poll(&mut self) -> Result<Option<Reply>, WorkerError> {
        match self { #[cfg(test)] Self::Native(w) => w.poll(), Self::Helper(w) => w.poll() }
    }
    pub(super) fn stop(&mut self) {
        match self { #[cfg(test)] Self::Native(w) => w.stop(), Self::Helper(w) => w.stop() }
    }
}
