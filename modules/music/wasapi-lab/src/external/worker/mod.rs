//! Native adapter compatibility facade; generic worker and service live in akula-music.
pub mod service;
#[cfg(windows)] mod native;
pub use akula_music::external::worker::{Backend,Fault,Operation,Reply,Response,Token,Phase,WorkerError,helper::HelperWorker};
use akula_music::external::worker::ExternalWorker as PortableWorker;

pub struct ExternalWorker(PortableWorker);
impl ExternalWorker {
    pub fn spawn<B:Backend+'static>(factory:impl FnOnce()->Result<B,Fault>+Send+'static)
        ->Result<Self,WorkerError>
    {
        PortableWorker::spawn(factory).map(Self)
    }
    pub fn phase(&self)->Phase { self.0.phase() }
    pub fn submit(&mut self,op:Operation)->Result<Token,WorkerError> { self.0.submit(op) }
    pub fn poll(&mut self)->Result<Option<Reply>,WorkerError> { self.0.poll() }
    pub fn stop(&self) { self.0.stop(); }
    pub fn join_finished(&mut self)->Result<bool,WorkerError> { self.0.join_finished() }
}
