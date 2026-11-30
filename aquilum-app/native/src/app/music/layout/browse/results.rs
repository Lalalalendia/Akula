use super::{Ids,Request,action,label,t,Flex,NewWidget,export,rows,grouped};
use super::super::super::browse::View;

pub(super) fn render(mut body:Flex,v:&View,ids:&mut Ids)->Flex {
    let (count,next)=if v.grouped {
        let Some(page)=v.groups.as_ref() else{return body;};
        (page.entries.len(),page.next_request().is_some())
    }else{
        let Some(page)=v.page.as_ref() else{return body;};
        (page.entries.len(),page.next_request().is_some())
    };
    if v.grouped {body=body.with_fixed(label(&t("musicPreview.historyGroupExportRaw")));}
    body=export::controls(body,v.export,ids);
    if count==0 {return body.with_fixed(label(&t("musicPreview.historyNoRows")));}
    let key=if v.grouped{"musicPreview.historyGroupPageCount"}else{"musicPreview.historyPageCount"};
    body=body.with_fixed(label(&format!("{}: {count}",t(key))));
    let mut nav=Flex::row();
    if v.previous {nav=nav.with_fixed(action(&t("musicPreview.historyPrevious"),Request::Previous,ids));}
    if next {nav=nav.with_fixed(action(&t("musicPreview.historyNext"),Request::Next,ids));}
    body=body.with_fixed(NewWidget::new(nav));
    if v.grouped {
        if let Some(page)=v.groups.as_ref(){body=grouped::render(body,page);}
    }else if let Some(page)=v.page.as_ref(){body=rows::render(body,page,ids);}
    body
}
