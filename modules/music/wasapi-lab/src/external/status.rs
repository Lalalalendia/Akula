use super::Capabilities;

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct MediaStatus {
    pub source:String,
    pub title:String,
    pub artist:String,
    pub album:String,
    pub playback:&'static str,
    pub position_ticks:i64,
    pub min_seek_ticks:i64,
    pub max_seek_ticks:i64,
    pub capabilities:Capabilities,
}
