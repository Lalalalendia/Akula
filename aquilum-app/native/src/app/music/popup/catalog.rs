use super::{MusicPopup,RenderRoot,WidgetId,ErasedAction};
use super::super::{catalog::{self,View,Mode},layout::Action};
use crate::ui::dialog::Modal;
mod page; mod actions;

impl MusicPopup {
    pub(super) fn open_navigation(&mut self,root:&mut RenderRoot,action:Action) {
        if matches!(action,Action::OpenOfficial){crate::system::open_url("https://music.yandex.ru/");return;}
        let model=&self.controller.model; if model.maintenance.locked() || model.browser.active(){return;}
        if matches!(action,Action::NativeCatalog) && !self.controller.enter_direct(){return;}
        let Some((card,view,title))=page::build(&self.controller.model,action) else{return;};
        root.edit_widget(self.layer,|mut w|Modal::set_card(&mut w.downcast(),card,&crate::i18n::t(title)));
        self.catalog=Some(view);root.focus_on(Some(self.layer));
    }
}
