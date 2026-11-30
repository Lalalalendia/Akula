//! Exercise both moved APIs directly, without the native adapter crate.
use akula_music::external::{Control,MediaStatus,ProbeError,ipc::{self,Command,Request,Response as WireResponse},
    worker::{Backend,ExternalWorker,Fault,Operation,Phase,Response,service::serve}};
use std::{io::Cursor, thread,time::{Duration,Instant}};

struct Fake;
impl Backend for Fake {
    fn list(&mut self)->Result<Vec<String>,Fault> { Ok(vec!["fixture".into()]) }
    fn select(&mut self,_:usize)->Result<MediaStatus,Fault> { Err(ProbeError::NoSelection.into()) }
    fn status(&mut self)->Result<MediaStatus,Fault> { Err(ProbeError::NoSelection.into()) }
    fn control(&mut self,_:Control)->Result<bool,Fault> { panic!("no command admitted") }
    fn clear(&mut self) {}
}
fn wait(mut predicate:impl FnMut()->bool) {
    let end=Instant::now()+Duration::from_secs(8);
    while !predicate() { assert!(Instant::now()<end); thread::sleep(Duration::from_millis(2)); }
}
#[test]
fn portable_threaded_worker_and_service_share_the_contract() {
    let mut worker=ExternalWorker::spawn(||Ok(Fake)).unwrap();
    wait(||worker.phase()==Phase::Ready);
    let request=worker.submit(Operation::List).unwrap();
    wait(||match worker.poll().unwrap() {
        Some(reply)=>{assert_eq!(reply.request,request);
            assert_eq!(reply.result,Ok(Response::Listed{listing:request,names:vec!["fixture".into()]})); true}
        None=>false
    });
    worker.stop();
    wait(||worker.join_finished().unwrap());
    assert_eq!(worker.phase(),Phase::Closed);

    let mut requests=Vec::new();
    for (id,command) in [(1,Command::Hello),(2,Command::List)] {
        ipc::write_request(&mut requests,&Request{id,command}).unwrap();
    }
    let mut replies=Vec::new();
    serve(&mut Cursor::new(requests),&mut replies,||Ok(Fake)).unwrap();
    let mut replies=Cursor::new(replies);
    assert_eq!(ipc::read_reply(&mut replies).unwrap().unwrap().response,WireResponse::Ready);
    assert_eq!(ipc::read_reply(&mut replies).unwrap().unwrap().response,WireResponse::Listed(vec!["fixture".into()]));
    assert!(ipc::read_reply(&mut replies).unwrap().is_none());
}
