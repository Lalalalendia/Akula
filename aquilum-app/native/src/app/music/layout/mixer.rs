use super::{Action,Ids,Intent,Model,button,label,safe};
use super::super::model::mixer::Selected;
use akula_music::{external::{Control,worker::Token},volume::{Level,Request,channel::{Command,Row}}};
use crate::{i18n::t,ui::widgets::{SeekBar,SeekTo}};
use masonry::{core::{ErasedAction,WidgetId,NewWidget},widgets::Flex};

fn action(command:Command<Token>)->Action {Action::Worker(Intent::Mixer(command))}
fn row_name(row:&Row)->String {
    let name=safe(&row.label);
    match row.pid {Some(pid)=>format!("{name} (PID {pid})"),None=>name}
}

pub(in super::super) fn section(mut body:Flex,model:&Model,ids:&mut Ids)->Flex {
    if !model.ready{return body;}
    body=body.with_fixed(label(&t("musicPreview.volumeTitle")));
    let mixer=&model.mixer;
    if mixer.failed {body=body.with_fixed(label(&t("musicPreview.volumeUnavailable")));}
    if let Some(s)=mixer.selected.as_ref(){
        if !s.approved{
            body=body.with_fixed(label(&row_name(&s.row)))
                .with_fixed(label(&t("musicPreview.volumeConfirmHint")));
            if model.idle(){body=body.with_fixed(button(&t("musicPreview.volumeConfirm"),action(Command::Confirm{selection:s.token}),ids));}
        }else{body=compact(body,model,ids);}
    }else if model.idle() && let Some((revision,rows))=&mixer.listing {
        if rows.is_empty(){body=body.with_fixed(label(&t("musicPreview.volumeEmpty")));}
        for (index,row) in rows.iter().enumerate(){
            if row.status.is_some(){
                body=body.with_fixed(button(&format!("{}: {}",index+1,row_name(row)),
                    action(Command::Select{listing:*revision,index:index as u8}),ids));
            }
        }
    }
    if model.idle(){
        let mut row=Flex::row().with_fixed(button(&t("musicPreview.volumeList"),action(Command::List),ids));
        if mixer.listing.is_some() || mixer.selected.is_some(){
            row=row.with_fixed(button(&t("musicPreview.volumeClear"),action(Command::Clear),ids));
        }
        body=body.with_fixed(NewWidget::new(row));
    }
    body
}

pub(in super::super) fn compact(mut body:Flex,model:&Model,ids:&mut Ids)->Flex {
    let Some(s)=model.mixer.selected.as_ref().filter(|s|s.approved) else{return body;};
    body=body.with_fixed(label(&format!("{}: {} · {}%",t("musicPreview.volumeTitle"),row_name(&s.row),s.status.level.percent())));
    body.with_fixed(controls(s,model.idle(),ids))
}

fn controls(s:&Selected,enabled:bool,ids:&mut Ids)->NewWidget<Flex>{
    // SeekBar's accessibility scale is units/1000 and step 5000.
    // 0..100000 therefore exposes percent and five-point keyboard steps.
    let bar=SeekBar::new(&t("musicPreview.volumeTitle"),0,100_000,u64::from(s.status.level.percent())*1000,enabled);
    let mut row=Flex::row();
    if enabled {ids.volume_seek=Some((bar.id(),s.token));}
    row=row.with(bar,1.0);
    if enabled{
        let mute=if s.status.muted{"musicPreview.volumeUnmute"}else{"musicPreview.volumeMute"};
        row=row.with_fixed(button(&t(mute),action(Command::Set{selection:s.token,request:Request::Mute(!s.status.muted)}),ids))
            .with_fixed(button(&t("musicPreview.volumeRefresh"),action(Command::Status{selection:s.token}),ids));
    }else if s.status.muted{row=row.with_fixed(label(&t("musicPreview.volumeMuted")));}
    NewWidget::new(row)
}

impl Ids {
    pub(in super::super) fn slider_intent(&self,id:WidgetId,event:&ErasedAction)->Option<Intent>{
        let SeekTo(value)=event.downcast_ref::<SeekTo>()?;
        if let Some((_,selection))=self.volume_seek.filter(|(widget,_)|*widget==id){
            if *value>100_000{return None;}
            let level=Level::new(((*value+500)/1000) as u8)?;
            return Some(Intent::Mixer(Command::Set{selection,request:Request::Level(level)}));
        }
        let (_,selection)=self.seek.filter(|(widget,_)|*widget==id)?;
        Some(Intent::Control(selection,Control::SeekMs(*value)))
    }
}
