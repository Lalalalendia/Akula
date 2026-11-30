use super::super::{Action,Ids,Intent,controls};
use super::super::super::model::Selected;
use akula_music::external::Control;
use crate::{i18n::t,ui::{icons::{Icon,Shape},widgets::IconButton}};
use masonry::{core::NewWidget,widgets::Flex};

const PLAY:Icon=Icon::lucide(&[Shape::Path("m9 5 11 7-11 7Z")]);
const PAUSE:Icon=Icon::lucide(&[Shape::Rect{x:7.0,y:5.0,w:3.0,h:14.0,rx:1.0},Shape::Rect{x:14.0,y:5.0,w:3.0,h:14.0,rx:1.0}]);
const PREVIOUS:Icon=Icon::lucide(&[Shape::Path("M5 5v14m14-14-11 7 11 7Z")]);
const NEXT:Icon=Icon::lucide(&[Shape::Path("M19 5v14M5 5l11 7-11 7Z")]);
const BACK:Icon=Icon::lucide(&[Shape::Path("M11 5 3 12l8 7Zm10 0-8 7 8 7Z")]);
const FORWARD:Icon=Icon::lucide(&[Shape::Path("m3 5 8 7-8 7Zm10 0 8 7-8 7Z")]);

pub(in super::super::super) fn transport(s:&Selected,ids:&mut Ids)->NewWidget<Flex> {
    let offered=controls(&s.status);
    let mut row=Flex::row();
    for (key,icon) in [("musicPreview.previous",PREVIOUS),("musicPreview.back15",BACK),
        ("musicPreview.play",PLAY),("musicPreview.pause",PAUSE),
        ("musicPreview.forward15",FORWARD),("musicPreview.next",NEXT)] {
        if let Some((_,cmd))=offered.iter().find(|(k,_)|*k==key) {
            let both=s.status.capabilities.play && s.status.capabilities.pause;
            if both && ((*cmd==Control::Play && s.status.playback=="playing")
                || (*cmd==Control::Pause && matches!(s.status.playback,"paused"|"stopped"))) {continue;}
            let widget=NewWidget::new(IconButton::new(icon,t(key)));
            ids.actions.push((widget.id(),Action::Worker(Intent::Control(s.token,*cmd))));
            row=row.with_fixed(widget);
        }
    }
    NewWidget::new(row)
}
