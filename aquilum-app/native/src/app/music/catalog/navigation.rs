use super::{collection,view,native,Mode};
use masonry::{app::RenderRoot,core::{ErasedAction,NewWidget,WidgetId},widgets::Flex};
use std::time::Instant;

pub(in super::super) enum View {Browser(view::View),Collection(collection::Page),Native(Box<native::Page>)}
impl View {
    pub(in super::super) fn card(mode:Mode,initial:&str)->(NewWidget<Flex>,Self) {
        let (card,view)=view::View::card(mode,initial);(card,Self::Browser(view))
    }
    pub(in super::super) fn native()->(NewWidget<Flex>,Self) {
        let (card,page)=native::Page::new();(card,Self::Native(Box::new(page)))
    }
    pub(in super::super) fn collection()->(NewWidget<Flex>,Self) {
        let (card,page)=collection::Page::new(true);(card,Self::Collection(page))
    }
    pub(in super::super) fn action(&mut self,root:&mut RenderRoot,layer:WidgetId,id:WidgetId,action:&ErasedAction)->bool {
        match self {
            Self::Browser(v)=>v.action(root,layer,id,action),
            Self::Collection(v)=>v.action(root,layer,id,action),
            Self::Native(v)=>v.action(root,layer,id,action),
        }
    }
    pub(in super::super) fn poll(&mut self,root:&mut RenderRoot,layer:WidgetId,now:Instant) {
        match self {Self::Collection(v)=>v.poll(root,layer,now),Self::Native(v)=>v.poll(root,layer,now),_=>{}}
    }
    pub(in super::super) fn deadline(&self)->Option<Instant> {
        match self {Self::Browser(_)=>None,Self::Collection(v)=>v.deadline(),Self::Native(v)=>v.deadline()}
    }
}
