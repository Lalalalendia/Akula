//! Exercise the real Controller/model/layout against the actual portable IPC client.
use super::*;
use akula_music_wasapi_lab::external::{
    ipc::{self, Command, Reply, Response, supervisor::{Owner, Supervisor, Transport}},
    worker::HelperWorker,
};
use std::io::{self, Cursor, Read, Write};
use std::sync::{Mutex, Condvar};

#[derive(Default)]
struct Gate { open: Mutex<bool>, wake: Condvar }
impl Gate {
    fn release(&self) { *self.open.lock().unwrap() = true; self.wake.notify_all(); }
    fn wait(&self) {
        let ready = self.open.lock().unwrap();
        let _ready = self.wake.wait_while(ready, |open| !*open).unwrap();
    }
}
struct Reader { data: Cursor<Vec<u8>>, at: u64, gate: Arc<Gate> }
impl Read for Reader {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        if self.data.position() >= self.at { self.gate.wait(); }
        let n = if self.data.position() < self.at {
            buf.len().min((self.at - self.data.position()) as usize)
        } else { buf.len() };
        self.data.read(&mut buf[..n])
    }
}
struct Writer(Arc<Mutex<Vec<u8>>>);
impl Write for Writer {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        self.0.lock().unwrap().extend_from_slice(bytes); Ok(bytes.len())
    }
    fn flush(&mut self) -> io::Result<()> { Ok(()) }
}
struct TestOwner(Arc<Gate>);
impl Owner for TestOwner {
    fn cancel(&mut self) -> io::Result<()> { self.0.release(); Ok(()) }
}
impl Drop for TestOwner { fn drop(&mut self) { self.0.release(); } }
type Sent = Arc<Mutex<Vec<u8>>>;
fn setup(confirm: Response) -> (Controller, Arc<Gate>, Sent) {
    let mut bytes = Vec::new();
    let mut id = 1;
    for response in [Response::Ready, Response::Listed(vec!["same".into(),"same".into()]),
        Response::Selected(status("app-1".into()))] {
        ipc::write_reply(&mut bytes, &Reply { id, response }).unwrap(); id += 1;
    }
    let at = bytes.len() as u64;
    for response in [confirm, Response::Accepted(true), Response::Status(status("app-1".into()))] {
        ipc::write_reply(&mut bytes, &Reply { id, response }).unwrap(); id += 1;
    }
    let gate = Arc::new(Gate::default());
    let sent = Arc::new(Mutex::new(Vec::new()));
    let transport = Transport { owner: TestOwner(gate.clone()),
        reader: Reader { data: Cursor::new(bytes), at, gate: gate.clone() },
        writer: Writer(sent.clone()), diagnostics: io::empty() };
    let supervisor = Supervisor::start(move || Ok(transport), Duration::from_secs(8)).unwrap();
    let worker = HelperWorker::new(supervisor).unwrap();
    let mut c = Controller::with_worker(worker, Instant::now());
    wait(&mut c);
    (c, gate, sent)
}
fn commands(sent: &Sent) -> Vec<Command> {
    let bytes = sent.lock().unwrap();
    let mut rest = bytes.as_slice();
    let mut commands = Vec::new();
    loop {
        match ipc::read_request(&mut rest) {
            Ok(Some(request)) => commands.push(request.command),
            _ => return commands,
        }
    }
}
fn awaiting_confirm(c: &mut Controller, sent: &Sent) {
    let end = Instant::now() + Duration::from_secs(5);
    while !matches!(commands(sent).last(), Some(Command::Confirm { .. })) {
        assert!(Instant::now() < end);
        c.poll(Instant::now()); thread::sleep(Duration::from_millis(2));
    }
}
#[test]
fn helper_acknowledgement_is_required_before_ui_controls_or_history() {
    let (mut c, gate, sent) = setup(Response::Confirmed);
    let s = select(&mut c, 1);
    assert!(!c.action(Intent::Control(s, Control::Next), Instant::now()));
    assert!(c.action(Intent::Confirm(s), Instant::now()));
    awaiting_confirm(&mut c, &sent);
    assert!(!c.model.selected.as_ref().unwrap().approved);
    assert!(controls_in_card(&c).is_empty());
    assert!(!c.action(Intent::Observe(s, true), Instant::now()));
    assert!(!c.action(Intent::Control(s, Control::Next), Instant::now()));
    gate.release(); wait(&mut c);
    assert!(c.model.selected.as_ref().unwrap().approved);
    assert!(controls_in_card(&c).contains(&Control::Next));
    assert!(c.action(Intent::Control(s, Control::Next), Instant::now())); wait(&mut c);
    assert_eq!(c.model.notice, Notice::Accepted);
    assert_eq!(commands(&sent), vec![Command::Hello,Command::List,Command::Select{listing:2,index:1},
        Command::Confirm{selection:3},Command::Control{selection:3,command:Control::Next},Command::Status{selection:3}]);
    assert!(c.deadline().is_none());
}
#[test]
fn rejected_helper_confirmation_never_enables_controls_or_observation() {
    let (mut c, gate, sent) = setup(Response::Error(ipc::Fault::Stale));
    let s = select(&mut c, 1);
    assert!(c.action(Intent::Confirm(s), Instant::now())); awaiting_confirm(&mut c, &sent);
    gate.release(); wait(&mut c);
    assert_eq!(c.model.notice, Notice::RequestFailed);
    assert!(c.model.selected.is_none());
    assert!(!c.action(Intent::Control(s, Control::Next), Instant::now()));
    assert!(!c.action(Intent::Observe(s,true),Instant::now()));
    assert_eq!(commands(&sent).len(),4);
}
