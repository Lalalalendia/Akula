use super::{App,Popup,MusicPopup,RenderRoot,dialog};
use super::super::background::RailState;
use crate::{i18n::t,ui::widgets::IconButton};

impl App {
    pub(super) fn park_music(&mut self,root:&mut RenderRoot,popup:Box<MusicPopup>,mini:bool) {
        let MusicPopup{layer,ids,controller,closing}=*popup;
        let result=if mini {self.music_background.park_mini(controller,std::time::Instant::now())}
            else {self.music_background.park(controller)};
        match result {
            Ok(())=>{dialog::close(root,layer);self.sync_music_rail(root);if mini{self.sync_music_mini(root);}}
            Err(controller)=>{self.popup=Some(Popup::Music(Box::new(MusicPopup{layer,ids,controller,closing})));}
        }
    }

    pub(in super::super) fn sync_music_rail(&self,root:&mut RenderRoot) {
        let Some(chrome)=&self.chrome else{return;};
        let state=self.music_background.state();
        let key=match state {
            Some(RailState::Recording)=>"musicPreview.backgroundRecording",
            Some(RailState::Draining)=>"musicPreview.backgroundDraining",
            Some(RailState::Stopped)=>"musicPreview.backgroundStopped",
            None=>"musicPreview.title",
        };
        root.edit_widget(chrome.music_button,|mut widget| {
            let mut button=widget.downcast();
            IconButton::set_pressed(&mut button,state==Some(RailState::Recording));
            IconButton::set_label(&mut button,&t(key));
        });
    }

    /// The rail is reconstructed when navigating or changing workspaces.
    pub(in super::super::super) fn restore_music_rail(&mut self,root:&mut RenderRoot) {
        if self.music_background.state().is_some(){self.sync_music_rail(root);}
        if self.music_background.has_mini(){self.sync_music_mini(root);}
    }
}
