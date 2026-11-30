use super::{MusicPopup,RenderRoot};
use super::super::layout;
use crate::ui::dialog::Modal;

impl MusicPopup {
    pub(in super::super) fn refresh(&mut self,root:&mut RenderRoot) {
        if self.catalog.is_some(){return;}
        let (card,ids)=layout::card(&self.controller.model);
        root.edit_widget(self.layer,|mut widget|Modal::set_card(&mut widget.downcast(),card,&layout::title()));
        self.ids=ids;
        root.focus_on(Some(self.layer));
    }
}
