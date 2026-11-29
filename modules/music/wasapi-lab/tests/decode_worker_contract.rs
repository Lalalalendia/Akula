use akula_music::TrackKey;
use akula_music::playback::{Event, Player, Ticket, Track};
use akula_music::playback::pcm::Format;
use akula_music_wasapi_lab::decode_worker::{
    DecodeWorker, Feed, Source, SourceError, SourceRead, WorkerError, PACKET_SLOTS,
};
use akula_music_wasapi_lab::pump::{Pump, Transfer};
use std::num::NonZeroU64;
use std::sync::{Arc, atomic::{AtomicUsize, Ordering}, mpsc};
use std::thread;
use std::time::{Duration, Instant};

fn load() -> (Player, Ticket) {
    let mut p = Player::new(NonZeroU64::new(1).unwrap());
    let track = Track::new(TrackKey::new("mock", "track").unwrap(), 180_000).unwrap();
    let t = p.replace(vec![track], 0).unwrap().ticket();
    (p, t)
}

fn format() -> Format {
    Format::new(8_000, 1).unwrap()
}

fn wait(mut condition: impl FnMut() -> bool) {
    let deadline = Instant::now() + Duration::from_secs(5);
    while !condition() {
        assert!(Instant::now() < deadline, "worker did not make progress");
        thread::sleep(Duration::from_millis(1));
    }
}

fn ready(worker: &mut DecodeWorker, t: Ticket) {
    wait(|| worker.ready(t).unwrap().is_some());
}

struct Sequence {
    next: usize,
    end: usize,
    reads: Arc<AtomicUsize>,
}

impl Source for Sequence {
    fn format(&self) -> Format { format() }
    fn read(&mut self, output: &mut [i16]) -> Result<SourceRead, SourceError> {
        self.reads.fetch_add(1, Ordering::Relaxed);
        let n = output.len().min(self.end - self.next);
        if n == 0 { return Ok(SourceRead::End); }
        for (i, dst) in output[..n].iter_mut().enumerate() {
            *dst = (self.next + i) as i16;
        }
        self.next += n;
        Ok(SourceRead::Frames(n))
    }
}

fn sequence(t: Ticket, end: usize, reads: Arc<AtomicUsize>) -> DecodeWorker {
    DecodeWorker::spawn(t, move || Ok(Sequence { next: 0, end, reads })).unwrap()
}

#[test]
fn pool_backpressure_bounds_reads_without_consumer() {
    let (_, t) = load();
    let reads = Arc::new(AtomicUsize::new(0));
    let mut worker = sequence(t, 100_000, reads.clone());
    ready(&mut worker, t);
    wait(|| reads.load(Ordering::Relaxed) >= PACKET_SLOTS);
    thread::sleep(Duration::from_millis(50));
    assert_eq!(reads.load(Ordering::Relaxed), PACKET_SLOTS);
    worker.cancel();
    wait(|| worker.join_finished().unwrap());
    assert_eq!(worker.ready(t), Err(WorkerError::Stopped));
}

#[test]
fn exact_fifo_across_threads_and_partial_push() {
    let (_, t) = load();
    let mut worker = sequence(t, 4_321, Arc::new(AtomicUsize::new(0)));
    ready(&mut worker, t);
    let mut pump = Pump::new(format(), t, 1).unwrap();
    let mut actual = Vec::new();
    wait(|| {
        let _ = worker.feed(t, &mut pump).unwrap();
        pump.transfer(t, 8, |pcm| {
            actual.extend_from_slice(pcm);
            Ok::<_, ()>(())
        }).unwrap() == Transfer::InputDrained
    });
    assert_eq!(actual, (0..4_321).map(|i| i as i16).collect::<Vec<_>>());
    assert_eq!(worker.feed(t, &mut pump), Ok(Feed::End));
    wait(|| worker.join_finished().unwrap());
}

#[test]
fn pause_retag_preserves_continuous_packets_and_rejects_stale_calls() {
    let (mut p, t) = load();
    let reads = Arc::new(AtomicUsize::new(0));
    let mut worker = sequence(t, 100_000, reads.clone());
    ready(&mut worker, t);
    wait(|| reads.load(Ordering::Relaxed) >= PACKET_SLOTS);
    let mut pump = Pump::new(format(), t, 1).unwrap();
    assert_eq!(worker.feed(t, &mut pump), Ok(Feed::Accepted(8)));
    assert_eq!(worker.feed(t, &mut pump), Ok(Feed::Blocked));
    worker.set_paused(t, true).unwrap();
    let run = p.receive(t, Event::Ready).unwrap().unwrap().ticket();
    worker.retag(run).unwrap();
    pump.retag(run).unwrap();
    assert_eq!(worker.feed(t, &mut pump), Err(WorkerError::StaleTicket));
    assert_eq!(worker.retag(run), Err(WorkerError::StaleTicket));
    assert_eq!(worker.set_paused(t, false), Err(WorkerError::StaleTicket));
    pump.transfer(run, 8, |pcm| { assert_eq!(pcm, &[0,1,2,3,4,5,6,7]); Ok::<_, ()>(()) }).unwrap();
    assert_eq!(worker.feed(run, &mut pump), Ok(Feed::Accepted(8)));
    pump.transfer(run, 8, |pcm| { assert_eq!(pcm, &[8,9,10,11,12,13,14,15]); Ok::<_, ()>(()) }).unwrap();
    worker.cancel();
    wait(|| worker.join_finished().unwrap());
}

#[test]
fn wrong_pump_format_and_ticket_do_not_consume_packet() {
    let (mut p, t) = load();
    let mut worker = sequence(t, 8, Arc::new(AtomicUsize::new(0)));
    ready(&mut worker, t);
    let mut wrong = Pump::new(Format::new(48_000, 2).unwrap(), t, 1).unwrap();
    assert_eq!(worker.feed(t, &mut wrong), Err(WorkerError::FormatMismatch));
    let run = p.receive(t, Event::Ready).unwrap().unwrap().ticket();
    let mut pump = Pump::new(format(), t, 1).unwrap();
    pump.retag(run).unwrap();
    wait(|| match worker.feed(t, &mut pump) {
        Ok(Feed::Waiting) => false,
        Err(WorkerError::Pump(_)) => true,
        other => panic!("unexpected {other:?}"),
    });
    worker.retag(run).unwrap();
    assert_eq!(worker.feed(run, &mut pump), Ok(Feed::Accepted(8)));
    pump.transfer(run, 8, |pcm| { assert_eq!(pcm, &[0,1,2,3,4,5,6,7]); Ok::<_, ()>(()) }).unwrap();
    worker.cancel();
    wait(|| worker.join_finished().unwrap());
}

struct Blocking {
    entered: mpsc::Sender<()>,
    release: mpsc::Receiver<()>,
}

impl Source for Blocking {
    fn format(&self) -> Format { format() }
    fn read(&mut self, output: &mut [i16]) -> Result<SourceRead, SourceError> {
        self.entered.send(()).unwrap();
        self.release.recv().unwrap();
        output[0] = 9;
        Ok(SourceRead::Frames(1))
    }
}

#[test]
fn blocked_source_does_not_block_consumer_cancel_or_join_probe() {
    let (_, t) = load();
    let (entered, observed) = mpsc::channel();
    let (release, wait_release) = mpsc::channel();
    let mut worker = DecodeWorker::spawn(t, move || Ok(Blocking { entered, release: wait_release })).unwrap();
    ready(&mut worker, t);
    observed.recv_timeout(Duration::from_secs(5)).unwrap();
    let mut pump = Pump::new(format(), t, 1).unwrap();
    assert_eq!(worker.feed(t, &mut pump), Ok(Feed::Waiting));
    worker.cancel();
    assert_eq!(worker.feed(t, &mut pump), Err(WorkerError::Stopped));
    assert!(!worker.join_finished().unwrap());
    release.send(()).unwrap();
    wait(|| worker.join_finished().unwrap());
    assert_eq!(pump.queued_frames(), 0);
}

struct Broken(bool);
impl Source for Broken {
    fn format(&self) -> Format { format() }
    fn read(&mut self, out: &mut [i16]) -> Result<SourceRead, SourceError> {
        if self.0 { return Err(SourceError::Decode); }
        self.0 = true;
        out[0] = -1;
        Ok(SourceRead::Frames(1))
    }
}

#[test]
fn source_error_is_not_eof_and_follows_already_produced_pcm() {
    let (_, t) = load();
    let mut worker = DecodeWorker::spawn(t, || Ok(Broken(false))).unwrap();
    ready(&mut worker, t);
    let mut pump = Pump::new(format(), t, 1).unwrap();
    wait(|| match worker.feed(t, &mut pump) {
        Ok(Feed::Waiting) => false,
        Ok(Feed::Accepted(1)) => true,
        other => panic!("unexpected {other:?}"),
    });
    pump.transfer(t, 8, |pcm| { assert_eq!(pcm, &[-1]); Ok::<_, ()>(()) }).unwrap();
    wait(|| match worker.feed(t, &mut pump) {
        Ok(Feed::Waiting) => false,
        Err(WorkerError::Source(SourceError::Decode)) => true,
        other => panic!("unexpected {other:?}"),
    });
    assert_eq!(worker.feed(t, &mut pump), Err(WorkerError::Source(SourceError::Decode)));
    assert_eq!(pump.transfer::<()>(t, 8, |_| panic!()), Ok(Transfer::NeedInput));
    wait(|| worker.join_finished().unwrap());
}

#[test]
fn open_failure_is_reported_without_ready_or_fake_eof() {
    let (_, t) = load();
    let mut worker = DecodeWorker::spawn::<Sequence>(t, || Err(SourceError::Open)).unwrap();
    wait(|| match worker.ready(t) {
        Ok(None) => false,
        Err(WorkerError::Source(SourceError::Open)) => true,
        other => panic!("unexpected {other:?}"),
    });
    assert_eq!(worker.ready(t), Err(WorkerError::Source(SourceError::Open)));
    wait(|| worker.join_finished().unwrap());
}

struct Invalid;
impl Source for Invalid {
    fn format(&self) -> Format { format() }
    fn read(&mut self, out: &mut [i16]) -> Result<SourceRead, SourceError> {
        Ok(SourceRead::Frames(out.len() + 1))
    }
}

#[test]
fn malformed_source_frame_count_is_rejected() {
    let (_, t) = load();
    let mut worker = DecodeWorker::spawn(t, || Ok(Invalid)).unwrap();
    ready(&mut worker, t);
    let mut pump = Pump::new(format(), t, 1).unwrap();
    wait(|| match worker.feed(t, &mut pump) {
        Ok(Feed::Waiting) => false,
        Err(WorkerError::Source(SourceError::Protocol)) => true,
        other => panic!("unexpected {other:?}"),
    });
    assert_eq!(pump.queued_frames(), 0);
    wait(|| worker.join_finished().unwrap());
}
