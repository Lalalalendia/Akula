use super::super::{layout::{self,Action as FullAction},model::Intent};
use crate::ui::widgets::Pressed;
use masonry::core::{ErasedAction,WidgetId};

#[derive(Clone,Copy)]
pub(in super::super) enum Action {Open,Close,Worker(Intent)}

pub(in super::super) struct Ids {pub(super) open:WidgetId,pub(in super::super) inner:layout::Ids}
impl Ids {
    pub(in super::super) fn resolve(&self,id:WidgetId,action:&ErasedAction)->Option<Action> {
        if let Some(intent)=self.inner.slider_intent(id,action){return Some(Action::Worker(intent));}
        action.downcast_ref::<Pressed>()?;
        if id==self.open{return Some(Action::Open);}
        if id==self.inner.close{return Some(Action::Close);}
        self.inner.actions.iter().find_map(|(widget,a)|match a {
            FullAction::Worker(intent) if *widget==id=>Some(Action::Worker(*intent)),_=>None,
        })
    }
}
