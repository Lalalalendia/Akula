mod card; mod form;
mod preview; mod playback; mod video; mod events;

use crate::i18n::t;
use crate::ui::dialog::{CardSize, DialogAnswer, Modal};
use crate::ui::editor::TextEditor;
use crate::ui::handle::Handle;
use crate::ui::scroll::ScrollArea;
use crate::ui::widgets::Pressed;
use crate::video::preview::Playback;
use crate::workspace::speech_jobs::Dispatcher;
use crate::workspace::speech_jobs::transcript::{Reply, Response, Task};
use aquilum_core::background_jobs::{JobId, speech::edits, speech::playback::Transcript};
use masonry::accesskit::Role;
use masonry::app::RenderRoot;
use masonry::core::{ErasedAction, NewWidget, WidgetId};
use masonry::widgets::Flex;
use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;
use std::sync::mpsc::Receiver;

#[derive(Clone, Copy, PartialEq)]
pub(crate) enum Button {
    Close,
    Install,
    Page(i64),
    Edit(edits::CueId),
    Jump(i64),
    Toggle,
    Save,
    Discard,
}

pub(crate) struct Editor {
    layer: Option<WidgetId>,
    job: Option<JobId>,
    video: Option<video::Video>,
    page: Option<edits::Page>,
    edit: Option<(edits::Row, String)>,
    pending: Option<Receiver<Response>>,
    error: Option<String>,
    media: Option<Transcript>,
    pending_playback: Option<Button>,
    playback: Rc<RefCell<Playback>>,
    buttons: HashMap<WidgetId, Button>,
    input: Option<Handle<TextEditor>>,
    scroll: Option<Handle<ScrollArea<Flex>>>,
}

impl Editor {
    pub(crate) fn new(dispatcher: &Dispatcher, job: JobId) -> (NewWidget<Modal>, Self) {
        Self::with_task(dispatcher, job, Task::Page(0))
    }

    pub(crate) fn from_search(dispatcher: &Dispatcher, target: aquilum_core::background_jobs::speech::search::Target) -> (NewWidget<Modal>, Self) {
        Self::with_task(dispatcher, target.job, Task::Locate(target))
    }

    fn with_task(dispatcher: &Dispatcher, job: JobId, task: Task) -> (NewWidget<Modal>, Self) {
        Self::with_request(Some(job), dispatcher.transcript(job, task), None)
    }

    fn with_request(
        job: Option<JobId>,
        pending: Receiver<Response>,
        video: Option<video::Video>,
    ) -> (NewWidget<Modal>, Self) {
        let mut editor = Self {
            layer: None,
            job,
            video,
            page: None,
            edit: None,
            pending: Some(pending),
            error: None,
            media: None,
            pending_playback: None,
            playback: Rc::default(),
            buttons: HashMap::new(),
            input: None,
            scroll: None,
        };
        let layer = Modal::new(
            editor.card(),
            &label("transcript"),
            CardSize::Window(super::card_size),
            Role::Dialog,
            false,
        );
        editor.layer = Some(layer.id());
        (layer, editor)
    }

    pub(crate) fn layer(&self) -> WidgetId {
        self.layer.expect("transcript modal has a layer")
    }

    fn render(&mut self, root: &mut RenderRoot, reset_scroll: bool) {
        let offset = self
            .scroll
            .and_then(|handle| handle.get(root))
            .map(|area| area.inner().offset());
        let card = self.card();
        root.edit_widget(self.layer(), |mut widget| {
            Modal::set_card(&mut widget.downcast(), card, &label("transcript"))
        });
        if !reset_scroll && let (Some(scroll), Some(offset)) = (self.scroll, offset) {
            scroll.edit(root, |mut area| ScrollArea::set_offset(&mut area, offset));
        }
        root.focus_on(self.input.map(Handle::id).or(Some(self.layer())));
    }
}

fn label(key: &str) -> String {
    t(&format!("settings.system.speech.{key}"))
}

#[cfg(test)]
pub(crate) mod probe;
