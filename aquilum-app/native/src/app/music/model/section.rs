use super::Model;

#[derive(Clone,Copy,Debug,Default,Eq,PartialEq)]
pub(in super::super) enum Section {
    #[default] Player,
    Catalog,
    History,
}
impl Model {
    /// Navigation changes presentation only. In particular it cannot dismiss
    /// a pending destructive confirmation or the owned history browser.
    pub(in super::super) fn show(&mut self,section:Section)->bool {
        if self.maintenance.locked() || self.browser.active() || self.section==section {
            return false;
        }
        self.section=section;
        true
    }
}
