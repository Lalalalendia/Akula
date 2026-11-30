use super::{MusicPopup,RenderRoot,WidgetId,ErasedAction};
use super::super::{catalog::{self,View},layout::Action};
use crate::ui::dialog::Modal;

impl MusicPopup {
    pub(super) fn open_navigation(&mut self,root:&mut RenderRoot,action:Action) {
        let current=match action {
            Action::OpenOfficial=>{crate::system::open_url("https://music.yandex.ru/");return;}
            Action::Catalog(current)=>current,
            _=>return,
        };
        let model=&self.controller.model;
        if model.maintenance.locked() || model.browser.active(){return;}
        let initial=if current {let Some(q)=catalog::current_query(model) else{return;};q}else{String::new()};
        let (card,view)=View::card(&initial);
        root.edit_widget(self.layer,|mut w|Modal::set_card(&mut w.downcast(),card,&crate::i18n::t("musicCatalog.open")));
        self.catalog=Some(view);
        root.focus_on(Some(self.layer));
    }
    pub(super) fn catalog_action(&mut self,root:&mut RenderRoot,id:WidgetId,action:&ErasedAction)->bool {
        let Some(view)=self.catalog.as_mut() else{return false;};
        if view.action(root,self.layer,id,action) {
            self.catalog=None;self.refresh(root);
        }
        true
    }
}
