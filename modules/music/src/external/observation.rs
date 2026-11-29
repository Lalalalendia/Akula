//! Bounded, approximate progress from a selected external player's reports.
//! Never produces a rendered-frame ListenRecord or a provider track ID.
use super::MediaStatus; mod receipt;
use std::{collections::BTreeSet,time::{Duration,Instant}};

const MAX_LABELS:usize=256;
const MAX_FIELD_BYTES:usize=2048;
const MAX_READ:Duration=Duration::from_secs(1);
const MAX_GAP:Duration=Duration::from_secs(8);
const SEEK_TOLERANCE_TICKS:u128=2_500_000;

#[derive(Clone,Debug,Eq,Ord,PartialEq,PartialOrd)]
struct Label([String;4]);
impl Label {
    fn from_status(s:&MediaStatus)->Option<Self> {
        if s.source.trim().is_empty() || s.title.trim().is_empty() {return None;}
        let fields=[&s.source,&s.title,&s.artist,&s.album];
        if fields.iter().any(|v|v.len()>MAX_FIELD_BYTES) {return None;}
        Some(Self(fields.map(|v|v.to_owned())))
    }
}

struct Sample {
    label:Label,
    position:i64,
    started:Instant,
    received:Instant,
}

/// A local observation-window summary, NOT confirmed listening, scrobbles,
/// actual audible output, or provider-unique tracks.
#[derive(Clone,Copy,Debug,Default,Eq,PartialEq)]
pub struct Estimate {
    pub progress_ms:u64,
    pub distinct_labels:usize,
    pub labels_truncated:bool,
}

/// One selected session at a time. The host must break the chain on known
/// controls, reselection, opt-out, closure and rejected/stale replies.
#[derive(Default)]
pub struct Observer {
    previous:Option<Sample>,
    ticks:u128,
    labels:BTreeSet<Label>,
    truncated:bool,
}
impl Observer {
    /// Drop the baseline, retaining only this window's accumulated estimate.
    pub fn break_chain(&mut self) {self.previous=None;}

    pub fn summary(&self)->Estimate {
        Estimate{
            progress_ms:u64::try_from(self.ticks/10_000).unwrap_or(u64::MAX),
            distinct_labels:self.labels.len(),
            labels_truncated:self.truncated,
        }
    }

    /// Credit only plausible forward progress between two timely reports
    /// of Playing with identical metadata. Exclude both request windows from
    /// the cap. External seeks or pauses between reports remain unknowable.
    pub fn observe(&mut self,status:&MediaStatus,started:Instant,received:Instant)->bool {
        let prior=self.previous.take();
        if status.playback!="playing" || status.position_ticks<0
            || received.checked_duration_since(started).is_none_or(|d|d>MAX_READ)
        {return false;}
        let Some(label)=Label::from_status(status) else{return false;};
        let current=Sample{label,position:status.position_ticks,started,received};
        let credited=prior.as_ref().and_then(|p|{
            if p.label!=current.label {return None;}
            let gap=started.checked_duration_since(p.received)?;
            let span=received.checked_duration_since(p.started)?;
            if span>MAX_GAP || gap.is_zero() {return None;}
            let delta=u128::try_from(current.position.checked_sub(p.position)?).ok()?;
            if delta==0 || delta>span.as_nanos()/100+SEEK_TOLERANCE_TICKS {return None;}
            Some(delta.min(gap.as_nanos()/100))
        }).unwrap_or(0);
        if credited>0 {
            self.ticks=self.ticks.saturating_add(credited);
            if !self.labels.contains(&current.label) {
                if self.labels.len()<MAX_LABELS {self.labels.insert(current.label.clone());}
                else {self.truncated=true;}
            }
        }
        // Never re-establish a baseline from an overlapping/backdated reply.
        if prior.as_ref().is_none_or(|p|started>=p.received) {self.previous=Some(current);}
        credited>0
    }
}
