//! Bound modern Windows debug candidate. No runtime path/digest override.
use crate::admission::{ImageIdentity,pin_current,handoff::stdio::Session};
use akula_music_wasapi_lab::external::{
    ipc::supervisor::{Owner,Supervisor,Transport},worker::{HelperWorker,WorkerError},
};
use std::{io,sync::atomic::{AtomicBool,Ordering},time::Duration};

#[path="candidate/identity.rs"] mod identity;
static ACTIVE:AtomicBool=AtomicBool::new(false);
struct Lease;
impl Lease {
    fn acquire()->io::Result<Self> {
        ACTIVE.compare_exchange(false,true,Ordering::AcqRel,Ordering::Acquire)
            .map(|_|Self).map_err(|_|io::Error::other("music helper already active"))
    }
}
impl Drop for Lease {
    fn drop(&mut self){ACTIVE.store(false,Ordering::Release);}
}
// Field order retains admission until the process and its job/pins are dropped.
struct CandidateOwner {session:Session,_lease:Lease}
impl Owner for CandidateOwner {
    fn cancel(&mut self)->io::Result<()> {self.session.cancel()}
}
fn supervisor(identity:ImageIdentity)->io::Result<Supervisor> {
    Supervisor::start(move||{
        let lease=Lease::acquire()?;
        let mut session=Session::launch(pin_current(identity)?)?;
        let pipes=session.take_pipes()?;
        Ok(Transport{owner:CandidateOwner{session,_lease:lease},reader:pipes.output,
            writer:pipes.input,diagnostics:pipes.diagnostics})
    },Duration::from_secs(12))
}
/// An ordinary preview with no embedded binding is unchanged. A bound
/// candidate with an invalid/missing helper never falls back to native WinRT.
pub(crate) fn start_bound()->Option<Result<HelperWorker,WorkerError>> {
    let identity=option_env!("AKULA_MUSIC_HELPER_BUILD_ID")?;
    Some(identity::parse(identity).map_err(|_|WorkerError::Protocol)
        .and_then(|id|supervisor(id).map_err(|_|WorkerError::Spawn))
        .and_then(HelperWorker::new))
}
/// CI-only invocation from the actual candidate binary: handshake and
/// termination without List, selection, or opening any media session.
pub(crate) fn check()->io::Result<()> {
    use akula_music_wasapi_lab::external::ipc::supervisor::Phase;
    let identity=identity::parse(option_env!("AKULA_MUSIC_HELPER_BUILD_ID")
        .ok_or_else(||io::Error::other("unbound music candidate"))?)?;
    let mut supervisor=supervisor(identity)?;
    let end=std::time::Instant::now()+Duration::from_secs(15);
    while supervisor.phase()==Phase::Opening {
        if std::time::Instant::now()>=end {return Err(io::Error::other("helper startup timeout"));}
        std::thread::sleep(Duration::from_millis(10));
    }
    let ready=supervisor.phase()==Phase::Ready;
    supervisor.stop();
    let end=std::time::Instant::now()+Duration::from_secs(8);
    while !supervisor.join_finished() {
        if std::time::Instant::now()>=end {return Err(io::Error::other("helper teardown timeout"));}
        std::thread::sleep(Duration::from_millis(10));
    }
    if ready && supervisor.phase()==Phase::Closed {Ok(())}
    else {Err(io::Error::other("verified helper handshake or teardown failed"))}
}
