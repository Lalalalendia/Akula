use super::{App,Popup,MusicPopup,RenderRoot,Instant};
use super::super::{controller::Controller,layout};

impl App {
    pub(in crate::app) fn open_music(&mut self,root:&mut RenderRoot) {
        if self.popup.is_some(){return;}
        let was_mini=self.music_background.has_mini();
        let mut controller=if let Some(controller)=self.music_background.take() {
            self.sync_music_rail(root);if was_mini{self.sync_music_mini(root);}controller
        } else {Controller::open(Instant::now())
            .with_history_directory(self.workspace.data_dir.clone())};
        controller.set_foreground_live(true,Instant::now());let (layer,ids)=layout::dialog(&controller.model);
        let id=layer.id();
        crate::app::ui_actions::mount_modal(root,layer,id);
        self.popup=Some(Popup::Music(Box::new(MusicPopup{layer:id,ids,controller,closing:false})));
    }

}
