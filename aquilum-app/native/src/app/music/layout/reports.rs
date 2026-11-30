use super::{button,label,Action,Ids,Intent,Model};
use super::super::reports::{Period,Phase,Request}; mod ranking; mod activity;
use crate::i18n::t;
use masonry::widgets::Flex;

pub(super) fn section(mut body:Flex,model:&Model,ids:&mut Ids)->Flex {
    let v=&model.report;
    if v.phase==Phase::Unavailable{return body;}
    body=body.with_fixed(label(&t("musicPreview.reportTitle")));
    if v.phase!=Phase::Loading {
        body=body.with_fixed(button(&t("musicPreview.reportRefresh"),
            Action::Worker(Intent::Report(Request::Refresh)),ids));
    }
    match v.phase {
        Phase::Loading=>return body.with_fixed(label(&t("musicPreview.reportLoading"))),
        Phase::Failed=>return body.with_fixed(label(&t("musicPreview.reportFailed"))),
        Phase::Ready=>{},
        _=>return body,
    }
    let Some(report)=v.report.as_ref() else{return body;};
    if !report.report.exists {
        return body.with_fixed(label(&t("musicPreview.reportEmpty")));
    }
    body=body.with_fixed(label(&t("musicPreview.reportScope")));
    if let Some(at)=v.as_of(){
        body=body.with_fixed(label(&format!("{}: {}",t("musicPreview.reportAsOf"),at)));
    }
    for pair in Period::ALL.chunks(2) {
        let mut row=Flex::row();
        for &period in pair {
            let name=t(period.key());
            let text=if v.period==period {format!("• {name}")}else{name};
            row=row.with_fixed(button(&text,Action::Worker(Intent::Report(Request::Select(period))),ids));
        }
        body=body.with_fixed(masonry::core::NewWidget::new(row));
    }
    if let Some(totals)=v.totals() {
        let seconds=totals.estimated_ms/1000;
        body=body.with_fixed(label(&format!("{}: {:02}:{:02}:{:02}",t("musicPreview.reportDuration"),seconds/3600,(seconds/60)%60,seconds%60)))
            .with_fixed(label(&format!("{}: {}",t("musicPreview.reportLabels"),totals.distinct_labels)))
            .with_fixed(label(&format!("{}: {}",t("musicPreview.reportReceipts"),totals.observations)));
    }
    ranking::section(activity::section(body,v,ids),v,ids)
}
