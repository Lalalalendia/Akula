use super::super::{Action,Ids,Intent,button};
use super::super::super::model::Selected;
use akula_music::external::{Control,modes::{PlaybackModes,ModeRequest,RepeatMode}};
use crate::i18n::t;
use masonry::{core::NewWidget,widgets::Flex};

fn offered(m:PlaybackModes)->Vec<(&'static str,Control)> {
    let mut actions=Vec::new();
    if let Some(on)=m.shuffle {
        let target=ModeRequest::Shuffle(!on);
        if m.permits(target) {actions.push((if on{"musicPreview.shuffleOn"}else{"musicPreview.shuffleOff"},Control::Mode(target)));}
    }
    if let Some(state)=m.repeat {
        let (key,next)=match state {
            RepeatMode::Off=>("musicPreview.repeatOff",RepeatMode::List),
            RepeatMode::List=>("musicPreview.repeatList",RepeatMode::Track),
            RepeatMode::Track=>("musicPreview.repeatTrack",RepeatMode::Off),
        };
        let target=ModeRequest::Repeat(next);
        if m.permits(target){actions.push((key,Control::Mode(target)));}
    }
    actions
}
/// Reported states are shown, never optimistic toggles. The existing worker
/// reads a fresh status after each command, so the button targets change
/// only after the actual external player reports a different state.
pub(in super::super::super) fn mode_controls(s:&Selected,ids:&mut Ids)->Option<NewWidget<Flex>> {
    if !s.approved{return None;}
    let actions=offered(s.status.modes);
    if actions.is_empty(){return None;}
    let mut row=Flex::row();
    for (key,cmd) in actions {
        row=row.with_fixed(button(&t(key),Action::Worker(Intent::Control(s.token,cmd)),ids));
    }
    Some(NewWidget::new(row))
}
