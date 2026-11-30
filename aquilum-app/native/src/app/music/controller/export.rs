use super::Controller;
use std::{path::PathBuf,time::Instant};
use akula_music_storage::external::report::history::export::Format;

impl Controller {
    pub(in super::super) fn export_history(&mut self,format:Format,destination:PathBuf,now:Instant)->bool {
        if self.model.maintenance.locked(){return false;}
        let changed=self.browser.start_export(format,destination,now);
        self.model.browser=self.browser.view();changed
    }
}
