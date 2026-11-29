use akula_music_storage::external::{ExternalTotals,report::{dashboard::Dashboard,ranking::RankedList}};
use chrono::{DateTime,FixedOffset,Utc};
use std::sync::Arc;

#[derive(Clone,Copy,Debug,Default,Eq,PartialEq)]
pub(in super::super) enum Period {#[default] Day,Week,Month,AllTime}
impl Period {
    pub(in super::super) const ALL:[Self;4]=[Self::Day,Self::Week,Self::Month,Self::AllTime];
    pub(in super::super) fn key(self)->&'static str {
        match self {Self::Day=>"musicPreview.reportDay",Self::Week=>"musicPreview.reportWeek",
            Self::Month=>"musicPreview.reportMonth",Self::AllTime=>"musicPreview.reportAll"}
    }
    fn index(self)->usize {
        match self {Self::Day=>0,Self::Week=>1,Self::Month=>2,Self::AllTime=>3}
    }
}
#[derive(Clone,Copy,Debug,Default,Eq,PartialEq)]
pub(in super::super) enum Category {#[default] Tracks,Artists,Albums}
impl Category {
    pub(in super::super) const ALL:[Self;3]=[Self::Tracks,Self::Artists,Self::Albums];
    pub(in super::super) fn key(self)->&'static str {
        match self {Self::Tracks=>"musicPreview.rankTracks",Self::Artists=>"musicPreview.rankArtists",
            Self::Albums=>"musicPreview.rankAlbums"}
    }
}
#[derive(Clone,Copy,Debug,Eq,PartialEq)]
pub(in super::super) enum Request {Refresh,Select(Period),Rank(Category)}
#[derive(Clone,Copy,Debug,Default,Eq,PartialEq)]
pub(in super::super) enum Phase {#[default] Unavailable,Idle,Loading,Ready,Failed}
#[derive(Clone,Debug,Default,Eq,PartialEq)]
pub(in super::super) struct View {
    pub(in super::super) phase:Phase,
    pub(in super::super) period:Period,
    pub(in super::super) category:Category,
    pub(in super::super) report:Option<Arc<Dashboard>>,
    pub(super) offset_seconds:i32,
}
impl View {
    pub(in super::super) fn totals(&self)->Option<ExternalTotals> {
        let r=self.report.as_ref()?.report.totals;
        Some(match self.period {Period::Day=>r.day,Period::Week=>r.week,
            Period::Month=>r.month,Period::AllTime=>r.all_time})
    }
    pub(in super::super) fn ranking(&self)->Option<&RankedList> {
        let ranks=&self.report.as_ref()?.rankings[self.period.index()];
        Some(match self.category {Category::Tracks=>&ranks.tracks,Category::Artists=>&ranks.artists,
            Category::Albums=>&ranks.albums})
    }
    pub(in super::super) fn as_of(&self)->Option<String> {
        let timestamp=self.report.as_ref()?.report.bounds.end_ms.checked_sub(1)?;
        let offset=FixedOffset::east_opt(self.offset_seconds)?;
        Some(DateTime::<Utc>::from_timestamp_millis(timestamp)?.with_timezone(&offset)
            .format("%Y-%m-%d %H:%M:%S %:z").to_string())
    }
}
