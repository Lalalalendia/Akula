use akula_music_wasapi_lab::external::{
    Capabilities,Control,MediaStatus,ProbeError,MAX_SESSIONS,
    worker::{Backend,ExternalWorker,Fault,Operation,Phase,Response,Token,WorkerError},
};
use std::{rc::Rc,sync::{Arc,atomic::{AtomicUsize,AtomicBool,Ordering},mpsc},thread,time::{Duration,Instant}};

fn wait(mut predicate:impl FnMut()->bool) {
    let deadline=Instant::now()+Duration::from_secs(8);
    while !predicate(){assert!(Instant::now()<deadline,"external worker timeout");thread::sleep(Duration::from_millis(2));}
}
#[derive(Default)]
struct Witness {
    controls:AtomicUsize,
    target:AtomicUsize,
    selections:AtomicUsize,
    gone:AtomicBool,
    oversize:AtomicBool,
    reject:AtomicBool,
    dropped:AtomicBool,
}
struct Fake {
    probe:Arc<Witness>,
    selected:Option<usize>,
    block:Option<(mpsc::Sender<()>,mpsc::Receiver<()>)>,
    _thread_local:Rc<()>,
}
impl Fake {
    fn new(probe:Arc<Witness>)->Self {Self{probe,selected:None,block:None,_thread_local:Rc::new(())}}
}
impl Drop for Fake {
    fn drop(&mut self){self.probe.dropped.store(true,Ordering::Release);}
}
impl Backend for Fake {
    fn list(&mut self)->Result<Vec<String>,Fault> {
        if let Some((entered,release))=self.block.take(){entered.send(()).unwrap();release.recv().unwrap();}
        if self.probe.oversize.load(Ordering::Acquire){return Ok(vec!["large".into();MAX_SESSIONS+1])}
        Ok(vec!["app-A".into(),"app-B".into()])
    }
    fn select(&mut self,index:usize)->Result<MediaStatus,Fault> {
        self.probe.selections.fetch_add(1,Ordering::AcqRel);
        self.selected=Some(index);
        self.status()
    }
    fn status(&mut self)->Result<MediaStatus,Fault> {
        let i=self.selected.ok_or(Fault::Contract(ProbeError::NoSelection))?;
        if self.probe.gone.load(Ordering::Acquire){return Err(ProbeError::SessionGone.into())}
        Ok(MediaStatus{source:format!("app-{i}"),title:"track".into(),artist:"artist".into(),
            album:String::new(),playback:"paused",position_ticks:0,min_seek_ticks:0,
            max_seek_ticks:10_000_000, track_timing:None, artwork:None,modes:Default::default(),capabilities:Capabilities{play:true,next:true,..Capabilities::default()}})
    }
    fn control(&mut self,_:Control)->Result<bool,Fault> {
        let i=self.selected.ok_or(Fault::Contract(ProbeError::NoSelection))?;
        if self.probe.gone.load(Ordering::Acquire){return Err(ProbeError::SessionGone.into())}
        self.probe.controls.fetch_add(1,Ordering::AcqRel);
        self.probe.target.store(i,Ordering::Release);
        Ok(!self.probe.reject.load(Ordering::Acquire))
    }
    fn clear(&mut self){self.selected=None;}
}
fn spawn(probe:Arc<Witness>)->ExternalWorker {
    let w=ExternalWorker::spawn(move||Ok(Fake::new(probe))).unwrap();
    wait(||w.phase()==Phase::Ready);
    w
}
fn reply(w:&mut ExternalWorker,token:Token)->Result<Response,Fault>{
    let mut value=None;
    wait(||{
        if let Some(r)=w.poll().unwrap(){assert_eq!(r.request,token);value=Some(r.result);true}else{false}
    });
    value.unwrap()
}
fn call(w:&mut ExternalWorker,op:Operation)->Result<Response,Fault>{
    let token=w.submit(op).unwrap();reply(w,token)
}
fn list(w:&mut ExternalWorker)->Token {
    match call(w,Operation::List).unwrap(){Response::Listed{listing,names}=>{assert_eq!(names.len(),2);listing},x=>panic!("{x:?}")}
}
fn select(w:&mut ExternalWorker,listing:Token,index:usize)->Token {
    match call(w,Operation::Select{listing,index}).unwrap(){
        Response::Selected{selection,status}=>{assert_eq!(status.source,format!("app-{index}"));selection},
        x=>panic!("{x:?}"),
    }
}
fn next(selection:Token)->Operation{Operation::Control{selection,command:Control::Next}}

#[test]
fn explicit_selection_and_relisting_fence_stale_commands(){
    let p=Arc::new(Witness::default());let mut w=spawn(p.clone());
    let l=list(&mut w);let a=select(&mut w,l,0);let b=select(&mut w,l,1);
    assert_eq!(call(&mut w,next(a)),Err(Fault::Stale));
    assert_eq!(p.controls.load(Ordering::Acquire),0);
    assert_eq!(call(&mut w,next(b)),Ok(Response::Accepted(true)));
    assert_eq!(p.target.load(Ordering::Acquire),1);
    let l2=list(&mut w);
    assert_eq!(call(&mut w,Operation::Select{listing:l,index:0}),Err(Fault::Stale));
    assert_eq!(call(&mut w,next(b)),Err(Fault::Stale));
    let c=select(&mut w,l2,0);
    assert_eq!(call(&mut w,Operation::Clear{selection:c}),Ok(Response::Cleared));
    assert_eq!(call(&mut w,next(c)),Err(Fault::Stale));
    assert_eq!(p.controls.load(Ordering::Acquire),1);
}

#[test]
fn tokens_cannot_be_reused_in_another_worker(){
    let mut a=spawn(Arc::new(Witness::default()));
    let old_list=list(&mut a);let old=select(&mut a,old_list,0);
    let p=Arc::new(Witness::default());let mut b=spawn(p.clone());let l=list(&mut b);
    assert_eq!(call(&mut b,Operation::Select{listing:old_list,index:0}),Err(Fault::Stale));
    let selected=select(&mut b,l,1);
    assert_eq!(call(&mut b,next(old)),Err(Fault::Stale));
    assert_eq!(call(&mut b,next(selected)),Ok(Response::Accepted(true)));
    assert_eq!(p.controls.load(Ordering::Acquire),1);
    assert_eq!(p.target.load(Ordering::Acquire),1);
}

#[test]
fn invalid_index_and_disappearing_session_clear_authorization(){
    let p=Arc::new(Witness::default());let mut w=spawn(p.clone());
    let l=list(&mut w);let a=select(&mut w,l,0);
    assert_eq!(call(&mut w,Operation::Select{listing:l,index:2}),Err(ProbeError::InvalidSelection.into()));
    assert_eq!(call(&mut w,next(a)),Err(Fault::Stale));
    assert_eq!(p.selections.load(Ordering::Acquire),1);
    let b=select(&mut w,l,1);
    p.gone.store(true,Ordering::Release);
    assert_eq!(call(&mut w,Operation::Status{selection:b}),Err(ProbeError::SessionGone.into()));
    p.gone.store(false,Ordering::Release);
    assert_eq!(call(&mut w,next(b)),Err(Fault::Stale));
    assert_eq!(p.controls.load(Ordering::Acquire),0);
}

#[test]
fn failed_selection_and_oversized_listing_do_not_retain_old_target(){
    let p=Arc::new(Witness::default());let mut w=spawn(p.clone());
    let l=list(&mut w);let a=select(&mut w,l,0);
    p.gone.store(true,Ordering::Release);
    assert_eq!(call(&mut w,Operation::Select{listing:l,index:1}),Err(ProbeError::SessionGone.into()));
    p.gone.store(false,Ordering::Release);
    assert_eq!(call(&mut w,next(a)),Err(Fault::Stale));
    let b=select(&mut w,l,1);
    p.oversize.store(true,Ordering::Release);
    assert_eq!(call(&mut w,Operation::List),Err(ProbeError::TooManySessions.into()));
    assert_eq!(call(&mut w,next(b)),Err(Fault::Stale));
    assert_eq!(call(&mut w,Operation::Select{listing:l,index:0}),Err(Fault::Stale));
    assert_eq!(p.controls.load(Ordering::Acquire),0);
}

#[test]
fn rejected_external_command_is_not_retried_or_credited_as_playback(){
    let p=Arc::new(Witness::default());let mut w=spawn(p.clone());
    let l=list(&mut w);let s=select(&mut w,l,0);
    p.reject.store(true,Ordering::Release);
    assert_eq!(call(&mut w,next(s)),Ok(Response::Accepted(false)));
    assert_eq!(p.controls.load(Ordering::Acquire),1);
    assert!(matches!(call(&mut w,Operation::Status{selection:s}),Ok(Response::Status(_))));
    assert_eq!(p.controls.load(Ordering::Acquire),1);
}

#[test]
fn opening_and_unread_replies_are_bounded(){
    let p=Arc::new(Witness::default());
    let (release,rx)=mpsc::channel();
    let mut w=ExternalWorker::spawn(move||{rx.recv().unwrap();Ok(Fake::new(p))}).unwrap();
    assert_eq!(w.submit(Operation::List),Err(WorkerError::NotReady));
    release.send(()).unwrap();wait(||w.phase()==Phase::Ready);
    let req=w.submit(Operation::List).unwrap();
    assert_eq!(w.submit(Operation::List),Err(WorkerError::Busy));
    assert!(matches!(reply(&mut w,req),Ok(Response::Listed{..})));
    assert!(matches!(call(&mut w,Operation::List),Ok(Response::Listed{..})));
}

#[test]
fn stop_during_blocked_call_is_nonblocking_and_discards_late_reply(){
    let p=Arc::new(Witness::default());let owned=p.clone();
    let (entered,observed)=mpsc::channel();let (release,rx)=mpsc::channel();
    let mut w=ExternalWorker::spawn(move||{let mut b=Fake::new(owned);b.block=Some((entered,rx));Ok(b)}).unwrap();
    wait(||w.phase()==Phase::Ready);
    w.submit(Operation::List).unwrap();observed.recv_timeout(Duration::from_secs(5)).unwrap();
    assert_eq!(w.submit(Operation::List),Err(WorkerError::Busy));
    w.stop();
    assert!(!w.join_finished().unwrap());
    assert_eq!(w.poll(),Err(WorkerError::Closed));
    assert_eq!(w.submit(Operation::List),Err(WorkerError::Closed));
    assert!(!p.dropped.load(Ordering::Acquire));
    release.send(()).unwrap();
    wait(||w.join_finished().unwrap());
    assert!(p.dropped.load(Ordering::Acquire));
    assert_eq!(w.phase(),Phase::Closed);
}

#[test]
fn startup_failure_is_terminal(){
    let mut w=ExternalWorker::spawn(||Err::<Fake,_>(Fault::Native)).unwrap();
    wait(||w.join_finished().unwrap());
    assert_eq!(w.phase(),Phase::Failed);
    assert_eq!(w.submit(Operation::List),Err(WorkerError::Closed));
}
