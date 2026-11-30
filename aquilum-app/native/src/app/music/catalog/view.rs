use super::{search_url,valid};
use super::super::layout;
use crate::{i18n::t,ui::{dialog,editor::{TextAction,TextEditor},handle::Handle,search::{self,Placeholder},
    widgets::{Label,Pressed,TextButton,Variant},tokens::size}};
use masonry::{app::RenderRoot,core::{ErasedAction,NewWidget,PropertySet,WidgetId},layout::Length,
    properties::{Gap,Padding,types::CrossAxisAlignment},widgets::Flex};

pub(in super::super) struct View {
    field:Handle<TextEditor>,placeholder:Handle<Placeholder>,message:Handle<Label>,
    submit:WidgetId,back:WidgetId,draft:Option<String>,
}
impl View {
    pub(in super::super) fn card(initial:&str)->(NewWidget<Flex>,Self) {
        let (entry,field,placeholder)=search::field(initial,t("musicCatalog.hint"));
        let submit=NewWidget::new(TextButton::new(t("musicCatalog.submit"),Variant::Primary));
        let back=NewWidget::new(TextButton::new(t("musicCatalog.back"),Variant::Ghost));
        let message=layout::label(&t("musicCatalog.rule"));
        let view=Self{field,placeholder,message:Handle::of(&message),submit:submit.id(),back:back.id(),
            draft:valid(initial).map(str::to_owned)};
        let body=Flex::column().cross_axis_alignment(CrossAxisAlignment::Stretch)
            .with_fixed(layout::label(&t("musicCatalog.explanation"))).with_fixed(entry)
            .with_fixed(message).with_fixed(submit).with_fixed(back);
        let card=Flex::column().cross_axis_alignment(CrossAxisAlignment::Stretch)
            .with_fixed(dialog::header(&t("musicCatalog.open"),None::<NewWidget<TextButton>>))
            .with_fixed(NewWidget::new(body).with_props(PropertySet::new()
                .with(Gap::new(Length::px(size::SPACE_8))).with(Padding::all(Length::px(size::DIALOG_PADDING)))));
        (NewWidget::new(card),view)
    }

    /// True means return to music. Every non-catalog action is swallowed by
    /// the owning modal while this page is displayed.
    pub(in super::super) fn action(&mut self,root:&mut RenderRoot,layer:WidgetId,id:WidgetId,action:&ErasedAction)->bool {
        if id==layer && action.downcast_ref::<dialog::DialogAnswer>()==Some(&dialog::DialogAnswer::Cancel){return true;}
        if id==self.field.id() {
            match action.downcast_ref::<TextAction>() {
                Some(TextAction::Changed(text))=>self.update(root,text),
                Some(TextAction::Entered(text))=>{self.update(root,text);self.submit(root);}
                Some(TextAction::Cancelled)=>return true,
                _=>{}
            }
        }else if action.downcast_ref::<Pressed>().is_some(){
            if id==self.back{return true;}
            if id==self.submit{self.submit(root);}
        }
        false
    }
    fn update(&mut self,root:&mut RenderRoot,text:&str) {
        self.draft=valid(text).map(str::to_owned);
        self.placeholder.edit(root,|mut p|Placeholder::set_empty(&mut p,text.is_empty()));
        self.message.edit(root,|mut w|Label::set_text(&mut w,&t("musicCatalog.rule")));
    }
    fn submit(&self,root:&mut RenderRoot) {
        if let Some(url)=self.draft.as_deref().and_then(search_url){crate::system::open_url(&url);}
        else{self.message.edit(root,|mut w|Label::set_text(&mut w,&t("musicCatalog.invalid")));}
    }
}
