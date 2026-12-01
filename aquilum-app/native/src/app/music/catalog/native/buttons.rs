use super::{Page,Action};
use crate::{i18n::t,ui::widgets::{TextButton,Variant}};
use masonry::core::NewWidget;
impl Page{
    pub(super) fn button(&mut self,key:&str,action:Action,primary:bool)->NewWidget<TextButton>{
        let w=NewWidget::new(TextButton::new(t(key),if primary{Variant::Primary}else{Variant::Ghost}));
        self.actions.push((w.id(),action));w
    }
}
