use super::ProbeError;

/// GSMTC timestamps are 100-ns ticks. Reject overflow and unsupported
/// seek ranges instead of clamping to a different position.
pub fn seek_ticks(ms:u64,min:i64,max:i64)->Result<i64,ProbeError> {
    let ticks=ms.checked_mul(10_000).and_then(|v|i64::try_from(v).ok()).ok_or(ProbeError::InvalidSeek)?;
    if min<0 || max<=min || ticks<min || ticks>max {return Err(ProbeError::InvalidSeek);}
    Ok(ticks)
}

/// Optional media-item timestamps as reported by the selected player.
/// Not the seekable window, rendered PCM duration or provider metadata.
#[derive(Clone,Copy,Debug,Eq,PartialEq)]
pub struct TrackTiming {start_ticks:i64,end_ticks:i64}
impl TrackTiming {
    pub fn new(start_ticks:i64,end_ticks:i64)->Option<Self> {
        (start_ticks>=0 && end_ticks>start_ticks && end_ticks<i64::MAX)
            .then_some(Self{start_ticks,end_ticks})
    }
    pub fn bounds(self)->(i64,i64) {(self.start_ticks,self.end_ticks)}
    /// Fail closed on an inconsistent position instead of clamping it to a
    /// fabricated point on a track. The caller can display raw position.
    pub fn progress(self,position_ticks:i64)->Option<(i64,i64)> {
        if !(self.start_ticks..=self.end_ticks).contains(&position_ticks){return None;}
        Some((position_ticks-self.start_ticks,self.end_ticks-self.start_ticks))
    }
}
