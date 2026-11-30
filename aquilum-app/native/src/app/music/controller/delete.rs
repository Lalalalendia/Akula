use super::Controller;
use super::super::{browse::DeleteState,history::History};

impl Controller {
    pub(super) fn invalidate_deleted_history(&mut self) {
        if self.model.browser.deletion!=DeleteState::Running{return;}
        // No recorder is admitted in history mode. Discard cached aggregates
        // even on an uncertain deletion result, never display deleted totals.
        self.reports.close();self.model.report=self.reports.view();
        self.model.observation=Default::default();self.model.observation_used=false;
        if let Some(dir)=self.maintenance.directory().cloned() {
            self.history=History::default();self.history.configure(dir);
            self.model.history=self.history.view();
        }
    }
}
