use super::{Action,Page};
use super::super::super::layout;
use crate::{i18n::t,ui::{dialog,scroll::ScrollArea,tokens::size,widgets::{TextButton,Variant}}};
use masonry::{core::{NewWidget,PropertySet},layout::Length,properties::{Gap,Padding,types::CrossAxisAlignment},widgets::Flex};

impl Page {
    fn button(&mut self,key:&str,action:Action,primary:bool)->NewWidget<TextButton> {
        let button=NewWidget::new(TextButton::new(t(key),if primary{Variant::Primary}else{Variant::Ghost}));
        self.actions.push((button.id(),action));button
    }
    pub(super) fn build(&mut self)->NewWidget<Flex> {
        self.actions.clear();
        let mut body=Flex::column().cross_axis_alignment(CrossAxisAlignment::Stretch)
            .with_fixed(layout::label(&t("musicCollection.explanation")))
            .with_fixed(layout::label(&t(self.message)));
        if self.job.is_none() {
            if let Some((s,index))=self.snapshot.as_ref().zip(self.choice) {
                if let Some(c)=s.controls.get(index) {
                    body=body.with_fixed(layout::label(&s.window.title))
                        .with_fixed(layout::label(&s.window.signer))
                        .with_fixed(layout::label(&format!("{} [{} {}]",c.name,c.pattern,c.state)))
                        .with_fixed(layout::label(&t("musicCollection.confirmHint")))
                        .with_fixed(self.button("musicCollection.confirm",Action::Confirm,true))
                        .with_fixed(self.button("musicCollection.cancel",Action::Cancel,false));
                }
            }else{
                body=body.with_fixed(self.button("musicCollection.scan",Action::Scan,true));
                if let Some(s)=self.snapshot.as_ref() {
                    body=body.with_fixed(layout::label(&s.window.title)).with_fixed(layout::label(&s.window.signer))
                        .with_fixed(layout::label(&t("musicCollection.distinct")));
                    // Build immutable rows first; allocating widget IDs mutates Page.
                    let rows:Vec<_>=s.controls.iter().enumerate().filter(|(i,_)|s.distinct(*i))
                        .map(|(i,c)|(i,format!("{} [{} {}]",c.name,c.pattern,c.state))).collect();
                    if rows.is_empty(){body=body.with_fixed(layout::label(&t("musicCollection.empty")));}
                    for (i,label) in rows {
                        let row=Flex::row().with(layout::label(&label),1.0)
                            .with_fixed(self.button("musicCollection.select",Action::Choose(i),false));
                        body=body.with_fixed(NewWidget::new(row));
                    }
                }
            }
        }
        let body=NewWidget::new(body).with_props(PropertySet::new()
            .with(Gap::new(Length::px(size::SPACE_8))).with(Padding::all(Length::px(size::DIALOG_PADDING))));
        let back=self.button("musicCatalog.back",Action::Back,false);
        NewWidget::new(Flex::column().cross_axis_alignment(CrossAxisAlignment::Stretch)
            .with_fixed(dialog::header(&t("musicCollection.title"),Some(back)))
            .with(NewWidget::new(ScrollArea::new(body)),1.0))
    }
}
