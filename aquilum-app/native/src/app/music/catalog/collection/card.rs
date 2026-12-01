use super::{Action,Page};
use super::super::super::layout;
use crate::{i18n::t,ui::{dialog,scroll::ScrollArea,tokens::size,widgets::{TextButton,Variant}}};
use masonry::{core::{NewWidget,PropertySet},layout::Length,properties::{Gap,Padding,types::CrossAxisAlignment},widgets::Flex};

impl Page {
    pub(super) fn button(&mut self,key:&str,action:Action,primary:bool)->NewWidget<TextButton> {
        self.caption_button(&t(key),action,primary)
    }
    pub(super) fn caption_button(&mut self,caption:&str,action:Action,primary:bool)->NewWidget<TextButton> {
        let button=NewWidget::new(TextButton::new(caption,if primary{Variant::Primary}else{Variant::Ghost}));
        self.actions.push((button.id(),action));button
    }
    pub(super) fn build(&mut self)->NewWidget<Flex> {
        self.actions.clear();
        let mut body=Flex::column().cross_axis_alignment(CrossAxisAlignment::Stretch)
            .with_fixed(layout::label(&t("musicCollection.explanation")))
            .with_fixed(layout::label(&t(self.message)));
        if self.last_sent && self.message!="musicCollection.sent"{
            body=body.with_fixed(layout::label(&t("musicCollection.sent")));
        }
        if self.job.is_none() {
            if let Some((s,index))=self.snapshot.as_ref().zip(self.choice) {
                if let Some(c)=s.controls.get(index) {
                    body=body.with_fixed(layout::label(&s.window.title))
                        .with_fixed(layout::label(&s.window.signer))
                        .with_fixed(layout::label(&super::filter::description(c)))
                        .with_fixed(layout::label(&t("musicCollection.confirmHint")))
                        .with_fixed(self.button("musicCollection.confirm",Action::Confirm,true))
                        .with_fixed(self.button("musicCollection.cancel",Action::Cancel,false));
                }
            }else{
                body=self.listing(body);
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
