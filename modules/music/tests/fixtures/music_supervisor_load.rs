//! Deterministic command pressure with bounded synthetic CPU contention.
//! This is an IPC lifecycle witness, not a real ASR or audio benchmark.
use super::*;
use akula_music::volume::{Level,Request as Change,Status,channel::{Command as M,Answer as A,Row}};
use std::sync::{Arc,atomic::AtomicBool};

struct Pressure {
    stop:Arc<AtomicBool>,
    threads:Vec<thread::JoinHandle<()>>,
}
impl Pressure {
    fn start()->Self {
        let stop=Arc::new(AtomicBool::new(false));
        let n=thread::available_parallelism().map_or(1,|v|v.get().saturating_sub(1).clamp(1,2));
        let mut threads=Vec::new();
        for index in 0..n {
            let flag=stop.clone();
            threads.push(thread::spawn(move||{
                let mut value=index as u64+1;
                while !flag.load(Ordering::Acquire) {
                    for _ in 0..4096 {
                        value=value.rotate_left(7).wrapping_mul(0x9e3779b97f4a7c15);
                        std::hint::black_box(value);
                    }
                    thread::yield_now();
                }
            }));
        }
        Self{stop,threads}
    }
}
impl Drop for Pressure {
    fn drop(&mut self){
        self.stop.store(true,Ordering::Release);
        for worker in self.threads.drain(..){worker.join().expect("pressure worker");}
    }
}

#[test]
fn sustained_mixed_requests_remain_serial_and_release_owner_under_pressure(){
    const CYCLES:usize=128;
    let initial=Status{level:Level::new(40).unwrap(),muted:false};
    let updated=Status{level:Level::new(65).unwrap(),muted:true};
    let mut rows=vec![Response::Ready];
    for _ in 0..CYCLES {
        rows.extend([
            Response::Listed(vec!["app".into()]),Response::Selected(status()),Response::Confirmed,
            Response::Mixer(A::Listed(vec![Row{label:"audio".into(),pid:Some(1),status:Some(initial)}])),
            Response::Mixer(A::Selected(initial)),Response::Mixer(A::Confirmed(initial)),
            Response::Status(status()),Response::Mixer(A::Applied(updated)),
            Response::Accepted(false),Response::Mixer(A::Status(updated)),
            Response::Mixer(A::Cleared),Response::Cleared,
        ]);
    }
    let pressure=Pressure::start();
    let (mut s,w)=start(rows,vec![],Duration::from_secs(8));
    wait(||s.phase()==Phase::Ready);
    let begun=Instant::now();
    for _ in 0..CYCLES{
        let media=selected(&mut s);
        let Answer::Mixer(listing,A::Listed(rows))=answer(&mut s,Operation::Mixer(M::List)) else{panic!("mixer list")};
        assert_eq!(rows.len(),1);
        let Answer::Mixer(selection,A::Selected(value))=answer(&mut s,Operation::Mixer(M::Select{listing,index:0})) else{panic!("mixer selection")};
        assert_eq!(value,initial);
        assert!(matches!(answer(&mut s,Operation::Mixer(M::Confirm{selection})),Answer::Mixer(_,A::Confirmed(value)) if value==initial));
        assert_eq!(answer(&mut s,Operation::Status{selection:media}),Answer::Status(status()));
        assert!(matches!(answer(&mut s,Operation::Mixer(M::Set{selection,request:Change::Mute(true)})),Answer::Mixer(_,A::Applied(value)) if value==updated));
        assert_eq!(answer(&mut s,Operation::Control{selection:media,command:Control::Next}),Answer::Accepted(false));
        assert!(matches!(answer(&mut s,Operation::Mixer(M::Status{selection})),Answer::Mixer(_,A::Status(value)) if value==updated));
        assert!(matches!(answer(&mut s,Operation::Mixer(M::Clear)),Answer::Mixer(_,A::Cleared)));
        assert_eq!(answer(&mut s,Operation::Clear{selection:media}),Answer::Cleared);
    }
    let elapsed=begun.elapsed();
    let all=commands(&w);
    assert_eq!(all.len(),1+CYCLES*12);
    assert_eq!(all.iter().filter(|c|matches!(c,Command::Control{..})).count(),CYCLES);
    assert_eq!(all.iter().filter(|c|matches!(c,Command::Mixer(M::Set{..}))).count(),CYCLES);
    assert!(all[1..].chunks_exact(12).all(|cycle|
        matches!(cycle[0],Command::List) && matches!(cycle[11],Command::Clear{..})));
    s.stop();finish(&mut s,&w);
    assert_eq!(s.phase(),Phase::Closed);
    drop(pressure);
    println!("AKULA_MUSIC_MIXED_LOAD_PASS cycles={CYCLES} requests={} elapsed_ms={} native_audio=0",all.len()-1,elapsed.as_millis());
}
