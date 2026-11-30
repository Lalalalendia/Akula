use super::{App,RenderRoot,WidgetId,ErasedAction,Instant};
use super::super::{mini::Action,controller::Controller};
use crate::ui::widgets::Slot;
use masonry::{core::NewWidget,widgets::SizedBox};

impl App {
    pub(super) fn take_music_controller(&mut self,root:&mut RenderRoot)->Option<Controller> {
        let was_mini=self.music_background.has_mini();
        let controller=self.music_background.take()?;
        self.sync_music_rail(root);
        if was_mini {self.sync_music_mini(root);}
        Some(controller)
    }

    pub(in super::super) fn sync_music_mini(&mut self,root:&mut RenderRoot) {
        let Some(chrome)=&self.chrome else{return;};
        let slot=chrome.music_mini;
        let widget=self.music_background.mini_widget()
            .unwrap_or_else(||NewWidget::new(SizedBox::empty()).erased());
        root.edit_widget(slot,|mut w|Slot::set_child(&mut w.downcast(),widget));
    }

    pub(in crate::app) fn on_music_mini_action(&mut self,root:&mut RenderRoot,id:WidgetId,action:&ErasedAction)->bool {
        if self.popup.is_some(){return false;}
        let Some(action)=self.music_background.mini_action(id,action) else{return false;};
        let now=Instant::now();
        match action {
            Action::Open=>self.open_music(root),
            Action::Close=>{self.music_background.dismiss_mini(now);self.sync_music_mini(root);self.sync_music_rail(root);}
            Action::Worker(intent)=>{if self.music_background.mini_control(intent,now){self.sync_music_mini(root);self.sync_music_rail(root);}}
        }
        true
    }
}
