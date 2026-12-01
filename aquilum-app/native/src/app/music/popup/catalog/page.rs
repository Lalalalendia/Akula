use super::{catalog,View,Mode,Action};
use super::super::super::model::Model;
use masonry::{core::NewWidget,widgets::Flex};

pub(super) fn build(model:&Model,action:Action)->Option<(NewWidget<Flex>,View,&'static str)> {
        Some(match action {
            Action::Catalog(mode)=>{
                let initial=if mode==Mode::Current {let Some(q)=catalog::current_query(model) else{return None;};q}else{String::new()};
                let (card,view)=View::card(mode,&initial);(card,view,mode.title())
            }
            Action::NativeCatalog=>{let (card,view)=View::native();(card,view,"musicNative.title")}
            Action::Collection=>{let (card,view)=View::collection();(card,view,"musicCollection.title")}
            _=>return None,
        })
}
