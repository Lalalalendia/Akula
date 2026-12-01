use super::{collection,view,Mode};
use masonry::{app::RenderRoot,core::{ErasedAction,NewWidget,WidgetId},widgets::Flex};
use std::time::Instant;

pub(in super::super) enum View {Browser(view::View),Collection(collection::Page)}
impl View {
    pub(in super::super) fn card(mode:Mode,initial:&str)->(NewWidget<Flex>,Self) {
        let (card,view)=view::View::card(mode,initial);(card,Self::Browser(view))
    }
    pub(in super::super) fn collection()->(NewWidget<Flex>,Self) {
        let (card,page)=collection::Page::new(true);(card,Self::Collection(page))
    }
    pub(in super::super) fn action(&mut self,root:&mut RenderRoot,layer:WidgetId,id:WidgetId,action:&ErasedAction)->bool {
        match self {
            Self::Browser(v)=>v.action(root,layer,id,action),
            Self::Collection(v)=>v.action(root,layer,id,action),
        }
    }
    pub(in super::super) fn poll(&mut self,root:&mut RenderRoot,layer:WidgetId,now:Instant) {
        if let Self::Collection(v)=self{v.poll(root,layer,now);}
    }
    pub(in super::super) fn deadline(&self)->Option<Instant> {
        match self {Self::Browser(_)=>None,Self::Collection(v)=>v.deadline()}
    }
}
