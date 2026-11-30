use super::*;

impl App {
    pub(super) fn route_special_popup(&mut self, root: &mut RenderRoot, id: WidgetId, action: &ErasedAction) -> Option<Outcome> {
        if matches!(self.popup, Some(Popup::Transcript(_))) { return Some(self.on_standalone_transcript_action(root, id, action)); }
        if matches!(self.popup, Some(Popup::Settings { .. })) { return Some(self.on_settings_action(root, id, action)); }
        if matches!(self.popup, Some(Popup::Reader(_))) {
            return Some(self.on_reader_action(root, id, action));
        }
        if matches!(self.popup, Some(Popup::Search(_))) {
            return Some(self.on_search_action(root, id, action));
        }
        if matches!(self.popup, Some(Popup::Templates(_))) {
            return Some(self.on_templates_action(root, id, action));
        }
        if matches!(self.popup, Some(Popup::Workspaces(_))) {
            return Some(self.on_workspaces_action(root, id, action));
        }
        if matches!(self.popup, Some(Popup::Transfers(_))) {
            return Some(self.on_transfer_action(root, id, action));
        }
        None
    }
}
