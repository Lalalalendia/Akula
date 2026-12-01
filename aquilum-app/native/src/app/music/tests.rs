use super::{controller::Controller,layout::{self,Action},model::{Intent,Notice}};
use akula_music::external::{Capabilities,Control,MediaStatus,ProbeError};
use akula_music::external::worker::{Backend,ExternalWorker,Fault,Token};
use std::{sync::{Arc,atomic::{AtomicBool,AtomicUsize,Ordering},mpsc},thread,time::{Duration,Instant}};

#[derive(Default)]
struct Witness {
    controls:AtomicUsize,
    statuses:AtomicUsize,
    rejected:AtomicBool,
    gone:AtomicBool,
    changed_source:AtomicBool,
    empty_list:AtomicBool,
    modes:std::sync::Mutex<akula_music::external::modes::PlaybackModes>,
    playing:AtomicBool,
    position:std::sync::atomic::AtomicI64,
}
struct Fake {
    witness:Arc<Witness>,
    selected:Option<usize>,
    block:Option<(mpsc::Sender<()>,mpsc::Receiver<()>)>,
}
fn status(source:String)->MediaStatus {
    MediaStatus{source,title:"Track".into(),artist:"Artist".into(),album:"Album".into(),
        playback:"paused",position_ticks:300_000_000,min_seek_ticks:0,max_seek_ticks:600_000_000,track_timing:akula_music::external::TrackTiming::new(0,900_000_000),artwork:akula_music::external::Artwork::new(2,2,vec![128;16]),
        capabilities:Capabilities{play:true,pause:true,next:true,previous:false,seek:true},modes:Default::default()}
}
impl Backend for Fake {
    fn list(&mut self)->Result<Vec<String>,Fault> {
        if self.witness.empty_list.load(Ordering::Acquire){return Ok(Vec::new());}
        Ok(vec!["same-browser".into(),"same-browser".into()])
    }
    fn select(&mut self,index:usize)->Result<MediaStatus,Fault> {self.selected=Some(index);self.status()}
    fn status(&mut self)->Result<MediaStatus,Fault> {
        let i=self.selected.ok_or(Fault::Contract(ProbeError::NoSelection))?;
        self.witness.statuses.fetch_add(1,Ordering::AcqRel);
        if self.witness.gone.load(Ordering::Acquire){return Err(ProbeError::SessionGone.into());}
        let source=if self.witness.changed_source.load(Ordering::Acquire) {"changed".into()}else{format!("app-{i}")};
        let mut s=status(source);s.modes=*self.witness.modes.lock().unwrap();
        if self.witness.playing.load(Ordering::Acquire) {
            s.playback="playing";
            s.position_ticks=self.witness.position.load(Ordering::Acquire);
        }
        Ok(s)
    }
    fn control(&mut self,command:Control)->Result<bool,Fault> {
        if self.selected.is_none(){return Err(ProbeError::NoSelection.into());}
        self.witness.controls.fetch_add(1,Ordering::AcqRel);
        if let Some((entered,release))=self.block.take(){entered.send(()).unwrap();release.recv().unwrap();}
        let accepted=!self.witness.rejected.load(Ordering::Acquire);
        if accepted && let Control::Mode(mode)=command {let mut modes=self.witness.modes.lock().unwrap();match mode {akula_music::external::modes::ModeRequest::Shuffle(on)=>modes.shuffle=Some(on),akula_music::external::modes::ModeRequest::Repeat(value)=>modes.repeat=Some(value)}}
        Ok(accepted)
    }
    fn clear(&mut self){self.selected=None;}
}
fn wait(c:&mut Controller){
    let deadline=Instant::now()+Duration::from_secs(8);
    while c.deadline().is_some() {
        let now=Instant::now();
        assert!(now<deadline,"music preview timeout");
        c.poll(now);
        thread::sleep(Duration::from_millis(2));
    }
}
fn start(w:Arc<Witness>,block:Option<(mpsc::Sender<()>,mpsc::Receiver<()>)>)->Controller {
    let worker=ExternalWorker::spawn(move||Ok(Fake{witness:w,selected:None,block})).unwrap();
    let mut c=Controller::with_worker(worker,Instant::now());wait(&mut c);
    assert!(c.model.idle());assert_eq!(c.model.listing.as_ref().unwrap().1.len(),2);
    c
}
fn select(c:&mut Controller,index:usize)->Token {
    let listing=c.model.listing.as_ref().unwrap().0;
    assert!(c.action(Intent::Select(listing,index),Instant::now()));wait(c);
    c.model.selected.as_ref().unwrap().token
}
fn approve(c:&mut Controller,index:usize)->Token {
    let token=select(c,index);
    assert!(c.action(Intent::Confirm(token),Instant::now()));wait(c);
    token
}
fn controls_in_card(c:&Controller)->Vec<Control> {
    let (_card,ids)=layout::card(&c.model);
    ids.actions.into_iter().filter_map(|(_,a)|match a {
        Action::Worker(Intent::Control(_,command))=>Some(command),_=>None,
    }).collect()
}

#[test]
fn explicit_review_precedes_native_control_and_ui_buttons() {
    let w=Arc::new(Witness::default());let mut c=start(w.clone(),None);
    let s=select(&mut c,1);
    assert_eq!(c.model.selected.as_ref().unwrap().status.source,"app-1");
    assert!(!c.action(Intent::Control(s,Control::Play),Instant::now()));
    assert!(controls_in_card(&c).is_empty());assert!(layout::card(&c.model).1.seek.is_none());
    assert_eq!(w.controls.load(Ordering::Acquire),0);
    assert!(c.action(Intent::Confirm(s),Instant::now()));wait(&mut c);
    let cmds=controls_in_card(&c);assert_eq!(layout::card(&c.model).1.seek.unwrap().1,s);
    assert!(cmds.contains(&Control::Play));assert!(!cmds.contains(&Control::Pause));assert!(!cmds.contains(&Control::Previous));
    assert!(!c.action(Intent::Control(s,Control::Previous),Instant::now()));
    assert!(c.action(Intent::Control(s,Control::Play),Instant::now()));
    assert!(controls_in_card(&c).is_empty());assert!(layout::card(&c.model).1.seek.is_none());
    assert!(!c.action(Intent::Control(s,Control::Next),Instant::now()));
    wait(&mut c);
    assert_eq!(w.controls.load(Ordering::Acquire),1);
    assert_eq!(w.statuses.load(Ordering::Acquire),2);
    assert_eq!(c.model.notice,Notice::Accepted);
    assert!(c.deadline().is_none());
    live::foreground_refresh();
    modes::contract();
    helper::mixer_contract();
    sections::contract();
}

#[test]
fn relist_and_foreign_tokens_cannot_reauthorize_a_player() {
    let w=Arc::new(Witness::default());let mut c=start(w.clone(),None);
    let old_list=c.model.listing.as_ref().unwrap().0;
    let old=approve(&mut c,0);
    assert!(c.action(Intent::List,Instant::now()));wait(&mut c);
    assert!(!c.action(Intent::Confirm(old),Instant::now()));
    assert!(!c.action(Intent::Select(old_list,0),Instant::now()));
    let current=select(&mut c,1);
    assert_ne!(current,old);
    assert!(!c.action(Intent::Control(old,Control::Next),Instant::now()));
    assert!(!c.action(Intent::Confirm(old),Instant::now()));
    assert_eq!(w.controls.load(Ordering::Acquire),0);
    let mut foreign=start(Arc::new(Witness::default()),None);
    let other=approve(&mut foreign,0);
    assert!(!c.action(Intent::Confirm(other),Instant::now()));
}

#[test]
fn rejected_command_gets_one_status_read_and_no_retry() {
    let w=Arc::new(Witness::default());let mut c=start(w.clone(),None);
    let s=approve(&mut c,0);
    w.rejected.store(true,Ordering::Release);
    assert!(c.action(Intent::Control(s,Control::Next),Instant::now()));wait(&mut c);
    assert_eq!(c.model.notice,Notice::Rejected);
    assert_eq!(w.controls.load(Ordering::Acquire),1);
    assert_eq!(w.statuses.load(Ordering::Acquire),2);
    assert!(c.model.idle());assert!(c.deadline().is_none());
}

#[test]
fn failed_or_changed_source_requires_new_explicit_selection() {
    let w=Arc::new(Witness::default());let mut c=start(w.clone(),None);
    let s=approve(&mut c,0);
    w.changed_source.store(true,Ordering::Release);
    assert!(c.action(Intent::Status(s),Instant::now()));wait(&mut c);
    assert_eq!(c.model.notice,Notice::RequestFailed);
    assert!(c.model.selected.is_none());assert!(c.model.listing.is_none());
    assert!(!c.action(Intent::Control(s,Control::Play),Instant::now()));
    w.changed_source.store(false,Ordering::Release);
    assert!(c.action(Intent::List,Instant::now()));wait(&mut c);
    let s=approve(&mut c,0);w.gone.store(true,Ordering::Release);
    assert!(c.action(Intent::Status(s),Instant::now()));wait(&mut c);
    assert!(c.model.selected.is_none());assert!(controls_in_card(&c).is_empty());
    assert_eq!(w.controls.load(Ordering::Acquire),0);
}

#[test]
fn hung_native_request_times_out_without_waiting_or_retrying() {
    let w=Arc::new(Witness::default());
    let (entered,observed)=mpsc::channel();let (release,rx)=mpsc::channel();
    let mut c=start(w.clone(),Some((entered,rx)));let s=approve(&mut c,0);
    let now=Instant::now();
    assert!(c.action(Intent::Control(s,Control::Next),now));
    observed.recv_timeout(Duration::from_secs(5)).unwrap();
    assert!(c.poll(now+Duration::from_secs(16)));
    assert_eq!(c.model.notice,Notice::TimedOut);
    assert!(c.deadline().is_none());assert!(!c.model.ready);
    assert!(!c.action(Intent::List,Instant::now()));
    assert!(controls_in_card(&c).is_empty());
    release.send(()).unwrap();
    assert_eq!(w.controls.load(Ordering::Acquire),1);
    reconnect::after_timeout(&mut c,s,&w);
}

#[test]
fn display_bounds_seek_and_locales_are_explicit() {
    super::catalog::contract();
    let mut s=status("app".into());
    player_seek_window(&s);
    let commands=layout::controls(&s).into_iter().map(|(_,c)|c).collect::<Vec<_>>();
    assert!(commands.contains(&Control::SeekMs(15_000)));
    assert!(commands.contains(&Control::SeekMs(45_000)));
    s.position_ticks=10_000_000;
    let commands=layout::controls(&s).into_iter().map(|(_,c)|c).collect::<Vec<_>>();
    assert!(commands.contains(&Control::SeekMs(0)));
    assert!(commands.contains(&Control::SeekMs(16_000)));
    s.position_ticks=i64::MAX;
    assert!(!layout::controls(&s).iter().any(|(_,c)|matches!(c,Control::SeekMs(_))));
    assert_eq!(layout::safe("a\n\u{202e}b"),"a  b");
    assert_eq!(layout::safe(&"я".repeat(300)).chars().count(),240);
    let en:serde_json::Value=serde_json::from_str(include_str!("../../../assets/locales/en.json")).unwrap();
    let ru:serde_json::Value=serde_json::from_str(include_str!("../../../assets/locales/ru.json")).unwrap();
    let a=en["musicPreview"].as_object().unwrap();let b=ru["musicPreview"].as_object().unwrap();
    assert_eq!(a.keys().collect::<Vec<_>>(),b.keys().collect::<Vec<_>>());
    assert_eq!(a.len(),159);
    assert!(a.values().chain(b.values()).all(|v|v.as_str().is_some_and(|s|!s.is_empty())));
}

fn drain_request(c:&mut Controller) {
    let end=Instant::now()+Duration::from_secs(8);
    while c.model.pending.is_some() {
        let now=Instant::now();
        assert!(now<end,"pending observation timeout");
        c.poll(now);
        thread::sleep(Duration::from_millis(2));
    }
}

#[test]
fn observation_requires_explicit_selection_and_opt_in_and_stops_cleanly() {
    let w=Arc::new(Witness::default());
    let mut c=start(w.clone(),None);
    let s=select(&mut c,0);
    assert!(!c.action(Intent::Observe(s,true),Instant::now()));
    assert!(c.action(Intent::Confirm(s),Instant::now()));wait(&mut c);
    assert!(c.deadline().is_none());
    w.playing.store(true,Ordering::Release);
    assert!(c.action(Intent::Observe(s,true),Instant::now()));
    drain_request(&mut c);
    assert!(c.model.observing);
    assert_eq!(c.model.observation.summary().progress_ms,0);
    assert!(c.deadline().is_some());
    let reads=w.statuses.load(Ordering::Acquire);
    assert!(c.action(Intent::Observe(s,false),Instant::now()));
    assert!(!c.model.observing);
    assert!(c.deadline().is_none());
    assert!(!c.poll(Instant::now()+Duration::from_secs(30)));
    assert_eq!(w.statuses.load(Ordering::Acquire),reads);
    assert_eq!(w.controls.load(Ordering::Acquire),0);
    assert!(c.model.observation_used);
}

#[test]
fn observation_discards_in_flight_reply_after_opt_out_and_fences_reselection() {
    let w=Arc::new(Witness::default());
    let mut c=start(w.clone(),None);
    let s=approve(&mut c,0);
    w.playing.store(true,Ordering::Release);
    assert!(c.action(Intent::Observe(s,true),Instant::now()));
    assert!(c.action(Intent::Observe(s,false),Instant::now()));
    drain_request(&mut c);
    assert_eq!(c.model.observation.summary().progress_ms,0);
    assert!(c.deadline().is_none());
    assert!(c.action(Intent::Observe(s,true),Instant::now()));
    drain_request(&mut c);
    assert!(c.action(Intent::List,Instant::now()));
    wait(&mut c);
    assert!(!c.model.observing);
    let current=approve(&mut c,1);
    assert_ne!(s,current);
    assert!(!c.action(Intent::Observe(s,true),Instant::now()));
    assert!(c.deadline().is_none());
}

#[test]
fn observation_auto_status_is_bounded_and_failure_stops_sampling() {
    let w=Arc::new(Witness::default());
    let mut c=start(w.clone(),None);
    let s=approve(&mut c,0);
    assert!(c.action(Intent::Observe(s,true),Instant::now()));
    drain_request(&mut c);
    let due=c.deadline().unwrap();
    let reads=w.statuses.load(Ordering::Acquire);
    assert!(!c.poll(due-Duration::from_millis(1)));
    assert!(c.poll(due));
    assert!(c.model.pending.is_some());
    assert!(!c.poll(due));
    // Drive the synthetic scheduler forward while allowing the real worker
    // to deliver. Delayed/overlapping timing is never credited as listening.
    let end=Instant::now()+Duration::from_secs(8);
    while c.model.pending.is_some() {
        assert!(Instant::now()<end);
        let at=c.deadline().unwrap();
        c.poll(at);
        thread::sleep(Duration::from_millis(2));
    }
    assert_eq!(w.statuses.load(Ordering::Acquire),reads+1);
    assert_eq!(w.controls.load(Ordering::Acquire),0);
    let due=c.deadline().unwrap();
    w.gone.store(true,Ordering::Release);
    assert!(c.poll(due));
    let end=Instant::now()+Duration::from_secs(8);
    while c.model.pending.is_some() {
        assert!(Instant::now()<end);
        c.poll(c.deadline().unwrap());
        thread::sleep(Duration::from_millis(2));
    }
    assert!(!c.model.observing);
    assert!(c.model.selected.is_none());
    assert!(c.deadline().is_none());
}

#[path="tests/history.rs"] mod history;

#[path="tests/reports.rs"] mod reports;
#[path="tests/helper.rs"] mod helper;

#[path="tests/background.rs"] mod background;
#[path="tests/seek.rs"] mod seek; use seek::player_seek_window;
#[path="tests/live.rs"] mod live;
#[path="tests/reconnect.rs"] mod reconnect;

#[path="tests/modes.rs"] mod modes;

#[path="tests/sections.rs"] mod sections;
