use std::{collections::VecDeque, io::{self, Read, Write}, sync::{Arc, Condvar, Mutex, atomic::{AtomicUsize, Ordering}}};
use akula_music::external::ipc::supervisor::{Owner, Transport};

#[derive(Default)]
struct State { bytes: VecDeque<u8>, closed: bool }
#[derive(Clone, Default)]
struct Pipe(Arc<(Mutex<State>, Condvar)>);
impl Pipe {
    fn close(&self) {
        let (state, wake) = &*self.0;
        state.lock().unwrap().closed = true; wake.notify_all();
    }
}
pub struct Reader(Pipe);
impl Read for Reader {
    fn read(&mut self, out: &mut [u8]) -> io::Result<usize> {
        let (state, wake) = &*self.0.0;
        let mut state = state.lock().unwrap();
        while state.bytes.is_empty() && !state.closed { state = wake.wait(state).unwrap(); }
        let n = out.len().min(state.bytes.len());
        for v in &mut out[..n] { *v = state.bytes.pop_front().unwrap(); }
        Ok(n)
    }
}
pub struct Writer(pub Arc<Mutex<Vec<u8>>>);
impl Write for Writer {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        self.0.lock().unwrap().extend_from_slice(bytes); Ok(bytes.len())
    }
    fn flush(&mut self) -> io::Result<()> { Ok(()) }
}
pub struct FakeOwner { response: Pipe, diagnostic: Pipe, cancelled: Arc<AtomicUsize> }
impl Owner for FakeOwner {
    fn cancel(&mut self) -> io::Result<()> {
        self.cancelled.fetch_add(1, Ordering::SeqCst);
        self.response.close(); self.diagnostic.close(); Ok(())
    }
}
impl Drop for FakeOwner {
    fn drop(&mut self) { self.response.close(); self.diagnostic.close(); }
}
pub struct Witness { pub sent: Arc<Mutex<Vec<u8>>>, pub cancelled: Arc<AtomicUsize> }
pub fn transport(response: Vec<u8>, diagnostics: Vec<u8>) -> (Transport<FakeOwner, Reader, Writer, Reader>, Witness) {
    let replies = Pipe::default();
    replies.0.0.lock().unwrap().bytes.extend(response);
    let diag = Pipe::default();
    diag.0.0.lock().unwrap().bytes.extend(diagnostics);
    let witness = Witness { sent: Arc::new(Mutex::new(Vec::new())), cancelled: Arc::new(AtomicUsize::new(0)) };
    let owner = FakeOwner { response: replies.clone(), diagnostic: diag.clone(), cancelled: witness.cancelled.clone() };
    (Transport { owner, reader: Reader(replies), writer: Writer(witness.sent.clone()), diagnostics: Reader(diag) }, witness)
}
