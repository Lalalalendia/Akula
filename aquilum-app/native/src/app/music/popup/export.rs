use super::{MusicPopup,RenderRoot,Instant};
use akula_music_storage::external::report::history::export::Format;

impl MusicPopup {
    pub(super) fn export_history(&mut self,root:&mut RenderRoot,format:Format) {
        if !self.controller.model.browser.navigable(){return;}
        let (name,extension)=match format {Format::Csv=>("CSV","csv"),Format::Json=>("JSON","json")};
        if let Some(path)=rfd::FileDialog::new().add_filter(name,&[extension])
            .set_file_name(format!("akula-music-history.{extension}")).save_file()
            && self.controller.export_history(format,path,Instant::now()) {self.refresh(root);}
    }
}
