use super::*;
use std::sync::mpsc::TryRecvError;

impl Editor {
    pub(crate) fn action(
        &mut self,
        root: &mut RenderRoot,
        dispatcher: &Dispatcher,
        id: WidgetId,
        action: &ErasedAction,
    ) -> bool {
        let button = if id == self.layer()
            && action.downcast_ref::<DialogAnswer>() == Some(&DialogAnswer::Cancel)
        {
            Button::Close
        } else if let (Some(_), Some(button)) =
            (action.downcast_ref::<Pressed>(), self.buttons.get(&id))
        {
            *button
        } else {
            return false;
        };
        if button == Button::Close && self.edit.is_none() {
            return true;
        }
        if self.pending.is_some() {
            return false;
        }
        if button == Button::Install {
            self.install_video(dispatcher);
            self.render(root, false);
            return false;
        }
        let Some(job) = self.job else { return false };
        self.error = None;
        match button {
            Button::Close => {
                root.focus_on(self.input.map(Handle::id));
                return false;
            }
            Button::Page(number) if self.edit.is_none() => {
                self.pending = Some(dispatcher.transcript(job, Task::Page(number)));
            }
            Button::Edit(id) => {
                if let Some(row) = self
                    .page
                    .as_ref()
                    .and_then(|page| page.rows.iter().find(|row| row.id == id))
                {
                    self.edit = Some((row.clone(), row.cue.text.clone()));
                }
            }
            Button::Save => {
                if let Some((row, draft)) = self.edit.as_mut() {
                    if let Some(input) = self.input.and_then(|input| input.get(root)) {
                        *draft = input.inner().text();
                    }
                    self.pending = Some(
                        dispatcher.transcript(job, Task::Save(row.id, row.revision, draft.clone())),
                    );
                }
            }
            Button::Discard => self.edit = None,
            Button::Jump(_) | Button::Toggle => {
                self.capture_draft(root);
                if self.media.is_some() {
                    self.play(button);
                } else {
                    self.pending_playback = Some(button);
                    self.pending = Some(dispatcher.transcript(job, Task::VerifyMedia));
                }
            }
            Button::Page(_) | Button::Install => return false,
        }
        self.render(root, false);
        false
    }

    pub(crate) fn poll(&mut self, root: &mut RenderRoot) {
        let Some(pending) = self.pending.as_ref() else {
            return;
        };
        let mut changed = false;
        let reply = loop {
            match pending.try_recv() {
                Ok(Ok(Reply::VideoStatus(status))) => {
                    if let Some(video) = self.video.as_mut() {
                        video.status = status;
                        changed = true;
                    }
                    if status.terminal() {
                        self.pending = None;
                        self.render(root, false);
                        return;
                    }
                }
                Ok(response) => break response,
                Err(TryRecvError::Empty) => {
                    if changed {
                        self.render(root, false);
                    }
                    return;
                }
                Err(TryRecvError::Disconnected) => break Err(label("transcriptUnavailable")),
            }
        };
        self.pending = None;
        let playback = self.pending_playback.take();
        let mut reset_scroll = false;
        match reply {
            Ok(Reply::VideoPage(job, page)) => {
                self.job = Some(job);
                self.page = Some(page);
                reset_scroll = true;
            }
            Ok(Reply::VideoStatus(_)) => {
                unreachable!("video status handled while draining replies")
            }
            Ok(Reply::Page(page)) => {
                reset_scroll = self
                    .page
                    .as_ref()
                    .is_none_or(|old| old.number != page.number);
                self.page = Some(page);
            }
            Ok(Reply::Saved(row)) => {
                if let Some(existing) = self
                    .page
                    .as_mut()
                    .and_then(|page| page.rows.iter_mut().find(|existing| existing.id == row.id))
                {
                    *existing = row;
                }
                self.edit = None;
            }
            Ok(Reply::Located(page, media, time)) => {
                self.page = Some(page);
                self.media = Some(media);
                self.play(Button::Jump(time));
                reset_scroll = true;
            }
            Ok(Reply::Media(media)) => {
                self.media = Some(media);
                if let Some(button) = playback {
                    self.play(button);
                }
            }
            Err(error) => self.error = Some(error.chars().take(300).collect()),
        }
        self.render(root, reset_scroll);
    }
}
