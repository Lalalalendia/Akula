//! Visible foreground player outside the modal. All commands are scoped to
//! the existing confirmed selection; there is no provider or storage access.
use super::{layout::{self,player},model::Model};
use crate::{i18n::t,ui::{icons::{self,Icon,Shape},tokens::size,widgets::{IconButton,MusicArtwork,SeekBar}}};
use masonry::{core::{NewWidget,PropertySet},layout::Length,
    properties::{Gap,Padding,types::CrossAxisAlignment},widgets::Flex};

const EXPAND:Icon=Icon::lucide(&[Shape::Path("M14 4h6v6m0-6-7 7M10 20H4v-6m0 6 7-7")]);

mod actions; mod history;
pub(super) use actions::{Action,Ids};

pub(super) fn view(model:&Model)->(NewWidget<Flex>,Ids) {
    let open=NewWidget::new(IconButton::new(EXPAND,t("musicPreview.miniExpand")));
    let close=NewWidget::new(IconButton::new(icons::X,t(history::close_key(model))));
    let mut ids=Ids{open:open.id(),inner:layout::Ids{close:close.id(),actions:Vec::new(),search:None,seek:None,volume_seek:None,scroll:None,pulse:None}};
    let mut body=Flex::column().cross_axis_alignment(CrossAxisAlignment::Stretch);
    let mut header=Flex::row();
    let mut meta=Flex::column().cross_axis_alignment(CrossAxisAlignment::Stretch);
    if let Some(s)=model.selected.as_ref().filter(|s|s.approved) {
        let status=&s.status;
        let cover=MusicArtwork::compact(status.artwork.as_ref(),&t("musicPreview.artwork"));
        let track=format!("{} · {}",layout::safe(&status.title),layout::safe(&status.artist));
        meta=meta.with_fixed(layout::label(&track)).with_fixed(layout::pulse::time(model,&mut ids.inner,true,status));
        header=header.with_fixed(cover);
    }else{
        meta=meta.with_fixed(layout::label(&t(model.notice.key())));
    }
    meta=history::status(meta,model,&mut ids.inner);
    header=header.with(NewWidget::new(meta),1.0).with_fixed(open).with_fixed(close);
    body=body.with_fixed(NewWidget::new(header).with_props(PropertySet::new().with(Gap::new(Length::px(size::SPACE_8)))));
    if let Some(s)=model.selected.as_ref().filter(|s|s.approved) {
        let mut row=Flex::row();
        if model.idle(){row=row.with_fixed(player::transport(s,&mut ids.inner));}
        else {row=row.with_fixed(layout::label(&t("musicPreview.waiting")));}
        if let Some((lo,hi,pos))=player::seek_window(&s.status) {
            let bar=SeekBar::new(&t("musicPreview.seekRange"),lo,hi,pos,model.idle());
            if model.idle(){ids.inner.seek=Some((bar.id(),s.token));}
            row=row.with(bar,1.0);
        }
        body=body.with_fixed(NewWidget::new(row).with_props(PropertySet::new().with(Gap::new(Length::px(size::SPACE_8)))));if model.idle() && let Some(modes)=player::mode_controls(s,&mut ids.inner){body=body.with_fixed(modes);}
    }
    body=layout::mixer::compact(body,model,&mut ids.inner);(NewWidget::new(body).with_props(PropertySet::new().with(Gap::new(Length::px(size::SPACE_8)))
        .with(Padding::all(Length::px(size::SPACE_8)))),ids)
}
