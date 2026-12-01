use super::{collection,view,native};
use masonry::{app::RenderRoot,core::{ErasedAction,WidgetId}};
mod factory;
use std::time::Instant;

pub(in super::super) enum View {Browser(view::View),Collection(collection::Page),Native(Box<native::Page>)}
impl View {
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
