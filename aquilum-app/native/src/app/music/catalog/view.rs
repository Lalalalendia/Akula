use super::Mode;
mod card;
use crate::{i18n::t,ui::{dialog,editor::{TextAction,TextEditor},handle::Handle,search::Placeholder,widgets::{Label,Pressed}}};
use masonry::{app::RenderRoot,core::{ErasedAction,WidgetId}};

pub(in super::super) struct View {
    field:Handle<TextEditor>,placeholder:Handle<Placeholder>,message:Handle<Label>,
    submit:WidgetId,back:WidgetId,mode:Mode,target:Option<String>,
}
impl View {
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
        self.target=self.mode.target(text);
        self.placeholder.edit(root,|mut p|Placeholder::set_empty(&mut p,text.is_empty()));
        self.message.edit(root,|mut w|Label::set_text(&mut w,&t(self.mode.rule())));
    }
    fn submit(&self,root:&mut RenderRoot) {
        if let Some(url)=self.target.as_deref(){crate::system::open_url(url);}
        else{self.message.edit(root,|mut w|Label::set_text(&mut w,&t(self.mode.invalid())));}
    }
}
