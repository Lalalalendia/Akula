mod requests; pub(crate) use requests::{VideoRequest, VideoStatus};
use super::JobId;
use aquilum_core::background_jobs::speech::{edits, playback::Transcript};
use std::sync::mpsc::Sender;

pub(crate) enum Task {
    Page(i64),
    Save(edits::CueId, i64, String),
    VerifyMedia, Locate(aquilum_core::background_jobs::speech::search::Target),
}

pub(crate) enum Reply {
    Page(edits::Page),
    VideoPage(JobId, edits::Page),
    VideoStatus(VideoStatus),
    Saved(edits::Row),
    Media(Transcript), Located(edits::Page, Transcript, i64),
}

pub(crate) type Response = Result<Reply, String>;

pub(crate) struct Request {
    pub job: JobId,
    pub task: Task,
    pub reply: Sender<Response>,
}
