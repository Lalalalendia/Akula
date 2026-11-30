use super::{HistoryRow,ListeningGroup,MAX_GROUP_GAP_MS,ReportError};
use crate::StoreError;

#[derive(Default)]
pub(super) struct GroupFold(Option<ListeningGroup>);

impl ListeningGroup {
    fn new(r:HistoryRow)->Self {
        Self{first:r.key,last:r.key,estimated_ms:r.estimated_ms,observations:1,
            source:r.source,title:r.title,artist:r.artist,album:r.album}
    }
    fn continues(&self,r:&HistoryRow)->bool {
        self.last.session_id==r.key.session_id &&
        self.last.seq.checked_add(1)==Some(r.key.seq) &&
        r.key.observed_at_ms.checked_sub(self.last.observed_at_ms)
            .is_some_and(|gap|(1..=MAX_GROUP_GAP_MS).contains(&gap)) &&
        self.source==r.source && self.title==r.title && self.artist==r.artist && self.album==r.album
    }
    fn extend(&mut self,r:HistoryRow)->Result<(),ReportError> {
        self.estimated_ms=self.estimated_ms.checked_add(r.estimated_ms).ok_or(StoreError::InvalidInput)?;
        self.observations=self.observations.checked_add(1).ok_or(StoreError::InvalidInput)?;
        self.last=r.key;Ok(())
    }
}
impl GroupFold {
    pub(super) fn push(&mut self,row:HistoryRow)->Result<Option<ListeningGroup>,ReportError> {
        if let Some(group)=self.0.as_mut() {
            if group.continues(&row) {group.extend(row)?;return Ok(None);}
        }
        Ok(self.0.replace(ListeningGroup::new(row)))
    }
    pub(super) fn finish(self)->Option<ListeningGroup> {self.0}
}
