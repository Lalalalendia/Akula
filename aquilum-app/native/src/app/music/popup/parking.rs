use super::{App,Popup,MusicPopup,RenderRoot,dialog};

impl App {
    pub(super) fn park_music(&mut self,root:&mut RenderRoot,popup:Box<MusicPopup>,mini:bool) {
        let MusicPopup{layer,ids,controller,closing,catalog}=*popup;
        let result=if mini {self.music_background.park_mini(controller,std::time::Instant::now())}
            else {self.music_background.park(controller)};
        match result {
            Ok(())=>{dialog::close(root,layer);self.sync_music_rail(root);if mini{self.sync_music_mini(root);}}
            Err(controller)=>{self.popup=Some(Popup::Music(Box::new(MusicPopup{layer,ids,controller,closing,catalog})));}
        }
    }

}
