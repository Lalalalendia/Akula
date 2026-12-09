//! Single admitted, cancellable bridge request. No UI thread waits or retries.
use super::protocol::{self,Request,Reply,MAX_REPLY};
use std::{io::{Read,Write},process::{Child,Command,Stdio},
    sync::{Arc,atomic::{AtomicBool,Ordering},mpsc::{self,Receiver,TryRecvError}},
    thread,time::{Duration,Instant}};
use std::os::windows::process::CommandExt;

mod boundary;
static ADMITTED:AtomicBool=AtomicBool::new(false);
const LIMIT:Duration=Duration::from_secs(12);
const POLL:Duration=Duration::from_millis(100);
struct Lease;
impl Lease {
    fn acquire()->Result<Self,()> {
        ADMITTED.compare_exchange(false,true,Ordering::AcqRel,Ordering::Acquire).map(|_|Self).map_err(|_|())
    }
}
impl Drop for Lease {
    fn drop(&mut self){ADMITTED.store(false,Ordering::Release);}
}
struct ChildGuard(Child);
impl Drop for ChildGuard {
    fn drop(&mut self){let _=self.0.kill();let _=self.0.wait();}
}

pub(super) struct Job {
    cancel:Arc<AtomicBool>,
    result:Receiver<Result<Reply,()>>,
    due:Instant,
}
impl Job {
    pub(super) fn start(request:Request,now:Instant)->Result<Self,()> {
        let lease=Lease::acquire()?;
        let source=protocol::script(&request)?;
        let cancel=Arc::new(AtomicBool::new(false));
        let flag=cancel.clone();
        let (tx,result)=mpsc::sync_channel(1);
        thread::Builder::new().name("music-collection".into()).spawn(move||{
            let response=run(source,&flag);
            drop(lease); // All process and pipe cleanup is complete before publishing.
            let _=tx.send(response);
        }).map_err(|_|())?;
        Ok(Self{cancel,result,due:now+POLL})
    }
    pub(super) fn deadline(&self)->Instant {self.due}
    pub(super) fn poll(&mut self,now:Instant)->Option<Result<Reply,()>> {
        if now<self.due{return None;}
        match self.result.try_recv() {
            Ok(reply)=>Some(reply),
            Err(TryRecvError::Disconnected)=>Some(Err(())),
            Err(TryRecvError::Empty)=>{self.due=now+POLL;None}
        }
    }
}
impl Drop for Job {
    fn drop(&mut self){self.cancel.store(true,Ordering::Release);}
}

fn run(source:String,cancel:&AtomicBool)->Result<Reply,()> {
    let path=boundary::powershell()?;
    let job=boundary::Job::new()?;
    if cancel.load(Ordering::Acquire){return Err(());}
    let mut child=ChildGuard(Command::new(path)
        .args(["-NoLogo","-NoProfile","-NonInteractive","-STA","-Command",
            "& ([scriptblock]::Create([Console]::In.ReadToEnd()))"])
        .creation_flags(0x0800_0000)
        .stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null())
        .spawn().map_err(|_|())?);
    // The fixed bootstrap is waiting for stdin. Send no script until job
    // membership succeeds; dropping the job kills it even on host exit.
    job.assign(&child.0)?;
    let mut input=child.0.stdin.take().ok_or(())?;
    let output=child.0.stdout.take().ok_or(())?;
    let writer=thread::Builder::new().name("music-collection-input".into())
        .spawn(move||input.write_all(source.as_bytes())).map_err(|_|())?;
    let reader=thread::Builder::new().name("music-collection-output".into()).spawn(move||{
        let mut bytes=Vec::new();
        output.take((MAX_REPLY+1) as u64).read_to_end(&mut bytes).map(|_|bytes)
    });
    let end=Instant::now()+LIMIT;
    let status=wait_for_child(&mut child.0,cancel,reader.is_err(),end);
    // Close the job before joining the two bounded pipe owners, including
    // the timeout/cancellation path. No inherited descendant may hold pipes.
    drop(job);drop(child);
    let wrote=writer.join().map_err(|_|())?.map_err(|_|());
    let bytes=reader.map_err(|_|())?.join().map_err(|_|())?.map_err(|_|())?;
    status?;wrote?;protocol::decode(&bytes)
}

fn wait_for_child(child:&mut Child,cancel:&AtomicBool,reader_failed:bool,end:Instant)->Result<(),()> {
    loop {
        if reader_failed || cancel.load(Ordering::Acquire) || Instant::now()>=end {break Err(());}
        match child.try_wait() {
            Ok(Some(status))=>break if status.success(){Ok(())}else{Err(())},
            Ok(None)=>thread::sleep(Duration::from_millis(25)),
            Err(_)=>break Err(()),
        }
    }
}

#[cfg(test)]
pub(super) fn contract() {
    let now=Instant::now();
    let mut job=Job::start(Request::Probe,now).expect("fixed collection bridge");
    let end=now+Duration::from_secs(20);
    loop {
        assert!(Instant::now()<end,"bridge witness timeout");
        if let Some(reply)=job.poll(Instant::now()) {
            assert!(matches!(reply,Ok(Reply::Sent)),"fixed bridge response: {reply:?}");
            break;
        }
        thread::sleep(POLL);
    }
}
