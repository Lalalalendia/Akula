use super::{Action,Ids,Intent,Model,button,label};
use super::super::browse::{Phase,Request,can_open};
use crate::{i18n::t,ui::{editor::TextEditor,handle::Handle,search::{self,Placeholder}}};
mod export; mod rows; mod grouped; mod results; mod deletion; mod filters;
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
pub(super) fn section(mut body:Flex,model:&Model,ids:&mut Ids)->Flex {
    let v=&model.browser;
    body=body.with_fixed(label(&t("musicPreview.historyTitle")));
    if !v.grouped {body=body.with_fixed(label(&t("musicPreview.historyExplanation")));}
    if v.deletion.locked(){return deletion::locked(body,v,ids);}
    body=deletion::status(body,v);
    if v.export.busy(){return export::running(body,v.export,ids);}
    if !v.editable() {
        let key=if v.phase==Phase::Closing{"musicPreview.historyClosing"}else{"musicPreview.historyReading"};
        return body.with_fixed(label(&t(key)));
    }
    body=body.with_fixed(action(&t("musicPreview.historyBack"),Request::Back,ids));
    body=grouped::mode(body,v.grouped,ids);
    let (entry,field,placeholder)=search::field(&v.draft,t("musicPreview.historySearchHint"));
    ids.search=Some((field,placeholder));
    body=body.with_fixed(entry);
    body=filters::render(body,v,ids);
    body=body.with_fixed(action(&t("musicPreview.historyApply"),Request::Search,ids))
        .with_fixed(label(&t("musicPreview.historySearchRule")));
    if v.invalid {return body.with_fixed(label(&t("musicPreview.historyInvalid")));}
    if v.phase==Phase::Failed {return body.with_fixed(label(&t("musicPreview.historyReadFailed")));}
    if v.dirty {return body.with_fixed(label(&t("musicPreview.historyUnapplied")));}
    results::render(body,v,ids)
}
