use super::{Page,Action};
use super::super::super::layout;
use crate::{i18n::t,ui::{dialog,scroll::ScrollArea,search,tokens::size,widgets::{TextButton,Variant}}};
use masonry::{core::{NewWidget,PropertySet},layout::Length,properties::{Gap,Padding,types::CrossAxisAlignment},widgets::Flex};

impl Page{
    pub(super) fn button(&mut self,key:&str,action:Action,primary:bool)->NewWidget<TextButton>{
        let w=NewWidget::new(TextButton::new(t(key),if primary{Variant::Primary}else{Variant::Ghost}));
        self.actions.push((w.id(),action));w
    }
    pub(super) fn build(&mut self)->NewWidget<Flex>{
        self.actions.clear();self.field=None;self.position=None;
        let mut body=Flex::column().cross_axis_alignment(CrossAxisAlignment::Stretch)
            .with_fixed(layout::label(&t(self.message)));
        if let Some(code)=self.code.as_ref(){
            body=body.with_fixed(layout::label(&t("musicNative.code")))
                .with_fixed(layout::label(code))
                .with_fixed(self.button("musicNative.authorize",Action::Authorize,true));
        }else if let Some(account)=self.account.as_ref(){
            let name=account.login.as_deref().unwrap_or(&account.id);
            let name=layout::safe(name);
            let plus=match account.has_plus{Some(true)=>"musicNative.plus",Some(false)=>"musicNative.noPlus",None=>"musicNative.unknownPlus"};
            body=body.with_fixed(layout::label(&name)).with_fixed(layout::label(&t(plus)));
            if self.current.is_some(){
                body=self.controls(body);
            }else if self.due.is_none(){
                let (entry,field,placeholder)=search::field(&self.query,t("musicNative.hint"));
                self.field=Some((field,placeholder));
                body=body.with_fixed(entry).with_fixed(self.button("musicNative.search",Action::Search,true));
                if let Some(result)=self.result.clone(){body=super::results::append(self,body,&result);}
                body=body.with_fixed(self.button("musicNative.logout",Action::Logout,false));
            }
        }else if self.due.is_none(){
            body=body.with_fixed(self.button("musicNative.login",Action::Login,true))
                .with_fixed(self.button("musicNative.configure",Action::Configure,false))
                .with_fixed(self.button("musicNative.configureStream",Action::ConfigureStream,false));
        }
        let body=NewWidget::new(body).with_props(PropertySet::new()
            .with(Gap::new(Length::px(size::SPACE_8))).with(Padding::all(Length::px(size::DIALOG_PADDING))));
        let back=self.button("musicCatalog.back",Action::Back,false);
        NewWidget::new(Flex::column().cross_axis_alignment(CrossAxisAlignment::Stretch)
            .with_fixed(dialog::header(&t("musicNative.title"),Some(back)))
            .with(NewWidget::new(ScrollArea::new(body)),1.0))
    }
}
