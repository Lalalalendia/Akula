use super::{MusicPopup,RenderRoot,WidgetId,ErasedAction};
use crate::ui::{editor::TextAction,search::Placeholder};

impl MusicPopup {
    pub(super) fn edit_search(&mut self,root:&mut RenderRoot,id:WidgetId,action:&ErasedAction)->bool {
        let Some((field,placeholder))=self.ids.search else{return false;};
        if id!=field.id(){return false;}
        if let Some(TextAction::Changed(text))=action.downcast_ref::<TextAction>() {
            if self.controller.edit_history_search(text) {
                placeholder.edit(root,|mut p|Placeholder::set_empty(&mut p,text.is_empty()));
            }
        }
        true
    }
}
