use super::{Config, Manager, Notice};
use crate::workspace::speech_jobs::transcript::{Reply, Response, VideoRequest, VideoStatus};
use aquilum_core::background_jobs::{Job, JobId, Queue, Spec, State, speech};
use std::path::{Path, PathBuf};
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
    mpsc::Sender,
};
use std::thread::{self, JoinHandle};

pub(super) struct Pending {
    source: PathBuf,
    reply: Sender<Response>,
    stage: Stage,
    status: Option<VideoStatus>,
}

enum Stage {
    Toolkit,
    Preparing(Preparation),
    Queued(JobId),
    Started(JobId),
}

struct Preparation {
    cancelled: Arc<AtomicBool>,
    config: Config,
    worker: Option<JoinHandle<Result<Admission, String>>>,
}

enum Admission {
    Existing(JobId),
    New(Spec),
    ToolsRequired,
}

impl Drop for Preparation {
    fn drop(&mut self) {
        self.cancelled.store(true, Ordering::Relaxed);
    }
}

impl Manager<'_> {
    pub(super) fn open_video_transcript(&mut self, request: VideoRequest) {
        if let Some(pending) = self.video_transcript.as_mut() {
            if pending.source == request.source {
                pending.reply = request.reply;
                pending.status = None;
                return;
            }
            if !matches!(pending.stage, Stage::Started(_)) {
                self.reply(&request.reply, Ok(Reply::VideoStatus(VideoStatus::Busy)));
                return;
            }
            // The single recognition worker continues even after its window closes.
            self.video_transcript = None;
        }
        let stage = if request.install {
            self.install_tools().map(|()| Stage::Toolkit)
        } else if self.installation.is_some() {
            Ok(Stage::Toolkit)
        } else {
            self.prepare_video(&request.source)
        };
        match stage {
            Ok(stage) => {
                self.video_transcript = Some(Pending {
                    source: request.source,
                    reply: request.reply,
                    stage,
                    status: None,
                })
            }
            Err(error) => self.reply(&request.reply, Err(error)),
        }
    }

    pub(super) fn poll_video_transcript(&mut self) {
        let Some(mut pending) = self.video_transcript.take() else {
            return;
        };
        match self.advance_video(&mut pending) {
            Ok(Some(reply)) => self.reply(&pending.reply, Ok(reply)),
            Ok(None) => self.video_transcript = Some(pending),
            Err(error) => self.reply(&pending.reply, Err(error)),
        }
    }

    fn advance_video(&mut self, pending: &mut Pending) -> Result<Option<Reply>, String> {
        let status = match &mut pending.stage {
            Stage::Toolkit => match self.view.installing_tools {
                Some(percent) => VideoStatus::Installing(percent),
                None => {
                    if let Some(Notice::Error(error)) = &self.view.notice {
                        return Err(error.clone());
                    }
                    pending.stage = self.prepare_video(&pending.source)?;
                    VideoStatus::Preparing
                }
            },
            Stage::Preparing(preparation) => {
                let worker = preparation.worker.as_ref().expect("active video admission");
                if worker.is_finished() {
                    let worker = preparation.worker.take().expect("finished video admission");
                    let result = worker
                        .join()
                        .map_err(|_| "video admission worker terminated")?;
                    let tools_changed = !preparation.config.same_tools(&self.config);
                    return self.finish_video_preparation(pending, result, tools_changed);
                }
                VideoStatus::Preparing
            }
            Stage::Queued(id) | Stage::Started(id) => {
                let id = *id;
                return self.advance_video_job(pending, id);
            }
        };
        self.publish_video_status(pending, status);
        Ok(None)
    }

    fn finish_video_preparation(&mut self, pending: &mut Pending, result: Result<Admission, String>, tools_changed: bool) -> Result<Option<Reply>, String> {
        if tools_changed {
            pending.stage = self.prepare_video(&pending.source)?;
            return Ok(None);
        }
        let id = match result? {
            Admission::Existing(id) => id,
            Admission::New(spec) => {
                self.bounds.clear();
                self.queue
                    .enqueue(&spec)
                    .map_err(|error| error.to_string())?
            }
            Admission::ToolsRequired => {
                return Ok(Some(Reply::VideoStatus(VideoStatus::ToolsRequired)));
            }
        };
        pending.stage = Stage::Queued(id);
        self.advance_video(pending)
    }

    fn advance_video_job(&mut self, pending: &mut Pending, id: JobId) -> Result<Option<Reply>, String> {
        let mut job = self.job(id)?;
        let started = matches!(pending.stage, Stage::Started(_));
        let active = self.worker.as_ref().is_some_and(|worker| worker.id == id);
        if let Some(reply) = self.video_job_reply(id, &mut job, started)? {
            return Ok(Some(reply));
        }
        let status = if active {
            pending.stage = Stage::Started(id);
            VideoStatus::Recognizing {
                committed: job.committed,
                total: job.total,
            }
        } else if started {
            return match &self.view.notice {
                Some(Notice::MemoryPressure) => {
                    Ok(Some(Reply::VideoStatus(VideoStatus::MemoryPressure)))
                }
                Some(Notice::Error(error)) => Err(error.clone()),
                _ => Ok(Some(Reply::VideoStatus(VideoStatus::LeaseBusy))),
            };
        } else if self.worker.is_none() && self.installation.is_none() {
            self.start(id, false)?;
            pending.stage = Stage::Started(id);
            VideoStatus::Recognizing {
                committed: job.committed,
                total: job.total,
            }
        } else {
            VideoStatus::Queued
        };
        self.publish_video_status(pending, status);
        Ok(None)
    }

    fn video_job_reply(&self, id: JobId, job: &mut Job, started: bool) -> Result<Option<Reply>, String> {
        match job.state {
            State::Completed => return video_page(&self.queue, id),
            State::Paused | State::Cancelled | State::Failed if job.committed > 0 => {
                return video_page(&self.queue, id);
            }
            State::Cancelled => return stopped(job.state),
            State::Failed if started => {
                return Err(job
                    .error
                    .take()
                    .unwrap_or_else(|| "speech recognition failed".into()));
            }
            State::Paused if started => return stopped(job.state),
            _ => {}
        }
        Ok(None)
    }

    fn publish_video_status(&self, pending: &mut Pending, status: VideoStatus) {
        if pending.status != Some(status) {
            pending.status = Some(status);
            self.reply(&pending.reply, Ok(Reply::VideoStatus(status)));
        }
    }

    fn prepare_video(&self, path: &Path) -> Result<Stage, String> {
        let database = self.database.clone();
        let source = path.to_owned();
        let config = self.config.clone();
        let toolchain = config.clone();
        let cancelled = Arc::new(AtomicBool::new(false));
        let control = cancelled.clone();
        let worker = thread::Builder::new()
            .name("video-transcript-intake".into())
            .spawn(move || prepare(&database, &source, &toolchain, &control))
            .map_err(|error| error.to_string())?;
        Ok(Stage::Preparing(Preparation {
            cancelled,
            config,
            worker: Some(worker),
        }))
    }

    fn reply(&self, sender: &Sender<Response>, reply: Response) {
        if sender.send(reply).is_ok() {
            (self.wake)();
        }
    }
}

fn prepare(
    database: &Path,
    path: &Path,
    config: &Config,
    cancelled: &AtomicBool,
) -> Result<Admission, String> {
    let queue = Queue::open(database).map_err(|error| error.to_string())?;
    let check = &mut || {
        if cancelled.load(Ordering::Relaxed) {
            Err(speech::Error::Invalid(
                "video admission was cancelled".into(),
            ))
        } else {
            Ok(())
        }
    };
    if let Some(job) =
        speech::playback::local_job(&queue, path, check).map_err(|error| error.to_string())?
    {
        return Ok(Admission::Existing(job.id));
    }
    if config.paths().iter().any(Option::is_none) {
        return Ok(Admission::ToolsRequired);
    }
    let tools = config.verify()?;
    speech::prepare_enqueue(&tools, path, None, "auto", check)
        .map(Admission::New)
        .map_err(|error| error.to_string())
}

fn video_page(queue: &Queue, id: JobId) -> Result<Option<Reply>, String> {
    speech::edits::page(queue, id, 0)
        .map(|page| Some(Reply::VideoPage(id, page)))
        .map_err(|error| error.to_string())
}

fn stopped(state: State) -> Result<Option<Reply>, String> {
    Ok(Some(Reply::VideoStatus(VideoStatus::Stopped(state))))
}
