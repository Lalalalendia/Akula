use super::{MusicPopup,RenderRoot,WidgetId,ErasedAction};
use super::super::{catalog::{self,View,Mode},layout::Action};
use crate::ui::dialog::Modal;
mod page;

impl MusicPopup {
    pub(super) fn open_navigation(&mut self,root:&mut RenderRoot,action:Action) {
        if matches!(action,Action::OpenOfficial){crate::system::open_url("https://music.yandex.ru/");return;}
        let model=&self.controller.model; if model.maintenance.locked() || model.browser.active(){return;}
        let Some((card,view,title))=page::build(model,action) else{return;};
        if matches!(action,Action::NativeCatalog) && !self.controller.enter_direct(){return;}
        root.edit_widget(self.layer,|mut w|Modal::set_card(&mut w.downcast(),card,&crate::i18n::t(title)));
        self.catalog=Some(view);root.focus_on(Some(self.layer));
    }
    pub(super) fn catalog_action(&mut self,root:&mut RenderRoot,id:WidgetId,action:&ErasedAction)->bool {
        let Some(view)=self.catalog.as_mut() else{return false;};
        if view.action(root,self.layer,id,action) {
            let native=matches!(view,View::Native(_));self.catalog=None;
            if native{self.controller.set_foreground_live(true,std::time::Instant::now());}
            self.refresh(root);
        }
        true
    }
}
