use super::{Action,Ids,Intent,Model,button,label,safe};
use super::super::{browse::{Phase,Request,can_open},reports::Period};
use akula_music_storage::external::report::history::Field;
use crate::{i18n::t,ui::{editor::TextEditor,handle::Handle,search::{self,Placeholder}}};
use chrono::{DateTime,Local,Utc};
use masonry::{core::NewWidget,widgets::Flex};

pub(in super::super) type SearchField=(Handle<TextEditor>,Handle<Placeholder>);

fn action(text:&str,request:Request,ids:&mut Ids)->NewWidget<crate::ui::widgets::TextButton> {
    button(text,Action::Worker(Intent::Browse(request)),ids)
}
pub(super) fn offer(mut body:Flex,model:&Model,ids:&mut Ids)->Flex {
    if can_open(model) {
        body=body.with_fixed(action(&t("musicPreview.historyOpen"),Request::Open,ids));
    }else if model.browser.phase==Phase::Closed && (model.observing || model.history.busy()) {
        body=body.with_fixed(label(&t("musicPreview.historyStopFirst")));
    }
    body
}

fn choice(text:String,selected:bool)->String {
    if selected {format!("• {text}")}else{text}
}
fn fields()->[(Field,&'static str);4] {
    [(Field::Any,"musicPreview.historyAny"),(Field::Track,"musicPreview.track"),
        (Field::Artist,"musicPreview.artist"),(Field::Album,"musicPreview.album")]
}
pub(super) fn section(mut body:Flex,model:&Model,ids:&mut Ids)->Flex {
    let v=&model.browser;
    body=body.with_fixed(label(&t("musicPreview.historyTitle")))
        .with_fixed(label(&t("musicPreview.historyExplanation")));
    if !v.editable() {
        let key=if v.phase==Phase::Closing{"musicPreview.historyClosing"}else{"musicPreview.historyReading"};
        return body.with_fixed(label(&t(key)));
    }
    body=body.with_fixed(action(&t("musicPreview.historyBack"),Request::Back,ids));
    let (entry,field,placeholder)=search::field(&v.draft,t("musicPreview.historySearchHint"));
    ids.search=Some((field,placeholder));
    body=body.with_fixed(entry);
    for pair in Period::ALL.chunks(2) {
        let mut row=Flex::row();
        for &period in pair {
            row=row.with_fixed(action(&choice(t(period.key()),v.period==period),Request::Period(period),ids));
        }
        body=body.with_fixed(NewWidget::new(row));
    }
    for pair in fields().chunks(2) {
        let mut row=Flex::row();
        for &(field,key) in pair {
            row=row.with_fixed(action(&choice(t(key),v.field==field),Request::Field(field),ids));
        }
        body=body.with_fixed(NewWidget::new(row));
    }
    body=body.with_fixed(action(&t("musicPreview.historyApply"),Request::Search,ids))
        .with_fixed(label(&t("musicPreview.historySearchRule")));
    if v.invalid {return body.with_fixed(label(&t("musicPreview.historyInvalid")));}
    if v.phase==Phase::Failed {return body.with_fixed(label(&t("musicPreview.historyReadFailed")));}
    if v.dirty {return body.with_fixed(label(&t("musicPreview.historyUnapplied")));}
    let Some(page)=v.page.as_ref() else{return body;};
    if page.entries.is_empty() {return body.with_fixed(label(&t("musicPreview.historyNoRows")));}
    body=body.with_fixed(label(&format!("{}: {}",t("musicPreview.historyPageCount"),page.entries.len())));
    let mut nav=Flex::row();
    if v.previous {nav=nav.with_fixed(action(&t("musicPreview.historyPrevious"),Request::Previous,ids));}
    if page.next_request().is_some(){nav=nav.with_fixed(action(&t("musicPreview.historyNext"),Request::Next,ids));}
    body=body.with_fixed(NewWidget::new(nav));
    for r in &page.entries {
        let time=DateTime::<Utc>::from_timestamp_millis(r.key.observed_at_ms)
            .map(|at|at.with_timezone(&Local).format("%Y-%m-%d %H:%M:%S %:z").to_string())
            .unwrap_or_else(||r.key.observed_at_ms.to_string());
        let meta=[&r.title,&r.artist,&r.album,&r.source].into_iter()
            .filter(|s|!s.trim().is_empty()).map(|s|safe(s)).collect::<Vec<_>>().join(" · ");
        body=body.with_fixed(label(&format!("{time} · {}.{:03} s",r.estimated_ms/1000,r.estimated_ms%1000)))
            .with_fixed(label(&meta));
    }
    body
}
