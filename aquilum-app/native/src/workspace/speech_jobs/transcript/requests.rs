use super::{Request, Response, Task};
use crate::workspace::speech_jobs::{Command, Dispatcher, JobId};
use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver, Sender};

#[derive(Clone, Copy, Eq, PartialEq)]
pub(crate) enum VideoStatus {
    Preparing,
    Queued,
    Recognizing { committed: i64, total: Option<i64> },
    Installing(u8),
    ToolsRequired,
    Stopped(aquilum_core::background_jobs::State),
    MemoryPressure,
    LeaseBusy,
    Busy,
}

pub(crate) struct VideoRequest {
    pub source: PathBuf,
    pub install: bool,
    pub reply: Sender<Response>,
}

impl Dispatcher {
    pub(crate) fn video_transcript(&self, source: PathBuf, install: bool) -> Receiver<Response> {
        self.transcript_request(|reply| {
            Command::VideoTranscript(VideoRequest {
                source,
                install,
                reply,
            })
        })
    }

    pub(crate) fn transcript(&self, job: JobId, task: Task) -> Receiver<Response> {
        self.transcript_request(|reply| Command::Transcript(Request { job, task, reply }))
    }

    fn transcript_request(
        &self,
        command: impl FnOnce(Sender<Response>) -> Command,
    ) -> Receiver<Response> {
        let (reply, receiver) = mpsc::channel();
        self.send(command(reply));
        receiver
    }
}
