use super::{button,label,Action,Ids,Intent};
use super::super::super::{reports::{Category,Request,View},layout::safe};
use crate::i18n::t;
use masonry::{core::NewWidget,widgets::Flex};

pub(super) fn section(mut body:Flex,view:&View,ids:&mut Ids)->Flex {
    let Some(list)=view.ranking() else{return body;};
    body=body.with_fixed(label(&t("musicPreview.rankTitle")));
    let mut row=Flex::row();
    for category in Category::ALL {
        let name=t(category.key());
        let text=if view.category==category {format!("• {name}")}else{name};
        row=row.with_fixed(button(&text,Action::Worker(Intent::Report(Request::Rank(category))),ids));
    }
    body=body.with_fixed(NewWidget::new(row));
    if list.entries.is_empty(){return body.with_fixed(label(&t("musicPreview.rankEmpty")));}
    for (index,item) in list.entries.iter().enumerate() {
        let fields=match view.category {
            Category::Tracks=>vec![&item.title,&item.artist,&item.album,&item.source],
            Category::Artists=>vec![&item.artist,&item.source],
            Category::Albums=>vec![&item.album,&item.artist,&item.source],
        };
        let name=fields.into_iter().filter(|v|!v.trim().is_empty())
            .map(|v|safe(v)).collect::<Vec<_>>().join(" · ");
        let seconds=item.estimated_ms/1000;
        body=body.with_fixed(label(&format!("{}. {} — {:02}:{:02}:{:02}",index+1,name,
            seconds/3600,(seconds/60)%60,seconds%60)));
    }
    if list.truncated {body=body.with_fixed(label(&t("musicPreview.rankMore")));}
    body
}
