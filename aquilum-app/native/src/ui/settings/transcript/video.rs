use super::{Editor, label};
use crate::i18n::t_with;
use crate::ui::dialog::Modal;
use crate::workspace::speech_jobs::{Dispatcher, can_install_tools, transcript::VideoStatus};
use aquilum_core::background_jobs::State;
use masonry::core::NewWidget;
use std::path::PathBuf;

pub(super) struct Video {
    pub(super) source: PathBuf,
    pub(super) status: VideoStatus,
}

impl Editor {
    pub(crate) fn from_video(dispatcher: &Dispatcher, source: PathBuf) -> (NewWidget<Modal>, Self) {
        let pending = dispatcher.video_transcript(source.clone(), false);
        Self::with_request(
            None,
            pending,
            Some(Video {
                source,
                status: VideoStatus::Preparing,
            }),
        )
    }

    pub(super) fn can_install_video(&self) -> bool {
        self.video
            .as_ref()
            .is_some_and(|video| video.status == VideoStatus::ToolsRequired)
            && self.pending.is_none()
            && can_install_tools()
    }

    pub(super) fn install_video(&mut self, dispatcher: &Dispatcher) {
        if self.can_install_video()
            && let Some(video) = self.video.as_mut()
        {
            self.pending = Some(dispatcher.video_transcript(video.source.clone(), true));
            video.status = VideoStatus::Preparing;
            self.error = None;
        }
    }

    pub(super) fn message(&self) -> Option<String> {
        if let Some(error) = &self.error {
            return Some(error.clone());
        }
        if self.page.is_none()
            && let Some(video) = &self.video
        {
            return Some(video.status.label());
        }
        self.pending.is_some().then(|| label("transcriptLoading"))
    }
}

impl VideoStatus {
    pub(super) fn terminal(self) -> bool {
        matches!(
            self,
            Self::ToolsRequired
                | Self::Stopped(_)
                | Self::MemoryPressure
                | Self::LeaseBusy
                | Self::Busy
        )
    }

    fn label(self) -> String {
        match self {
            Self::Preparing => label("preparing"),
            Self::Queued => label("queued"),
            Self::Recognizing { committed, total } => match total.filter(|total| *total > 0) {
                Some(total) => format!(
                    "{} · {}%",
                    label("running"),
                    committed.saturating_mul(100) / total
                ),
                None => label("running"),
            },
            Self::Installing(percent) => t_with(
                "settings.system.speech.installProgress",
                &[("percent", &percent.to_string())],
            ),
            Self::ToolsRequired if can_install_tools() => label("toolkit"),
            Self::ToolsRequired => label("toolsHint"),
            Self::Stopped(State::Paused) => label("paused"),
            Self::Stopped(_) => label("cancelled"),
            Self::MemoryPressure => label("memoryPressure"),
            Self::LeaseBusy => label("leaseBusy"),
            Self::Busy => label("videoTranscriptBusy"),
        }
    }
}
