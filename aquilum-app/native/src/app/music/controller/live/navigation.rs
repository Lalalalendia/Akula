use super::{Controller,Section};
use std::time::Instant;

impl Controller {
    pub(in super::super) fn show_section(&mut self,section:Section,now:Instant)->bool {
        if !self.model.show(section){return false;}
        self.sync_live(now);
        self.sync_recovery(now);
        // Returning from an idle history view should read fresh metadata
        // promptly. Never interrupt the recorder or a pending native request.
        if self.live.due.is_some(){self.live.due=Some(now);}
        true
    }
}
