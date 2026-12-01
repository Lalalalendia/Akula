//! The catalog and history tabs do not render transport state. Compare their
//! actual visible inputs, rather than rebuilding on every worker transition.
use super::super::{catalog,browse,history,maintenance,model::{Model,Section},reports};
use akula_music::external::{observation::Estimate,worker::Token};

#[derive(PartialEq,Eq)]
pub(in super::super) enum Snapshot {
    Catalog(bool),
    History {
        stop:Option<Token>,
        observed:Option<Estimate>,
        history:history::View,
        report:reports::View,
        maintenance:maintenance::View,
        open:bool,
        stop_first:bool,
        clear:bool,
    },
}
pub(in super::super) fn snapshot(model:&Model)->Option<Snapshot>{
    // Locked subviews and the player retain their existing render contract.
    if model.maintenance.locked() || model.browser.active(){return None;}
    Some(match model.section {
        Section::Player=>return None,
        Section::Catalog=>Snapshot::Catalog(catalog::current_query(model).is_some()),
        Section::History=>Snapshot::History{
            stop:model.selected.as_ref().filter(|s|s.approved && model.observing).map(|s|s.token),
            observed:model.observation_used.then(||model.observation.summary()),
            history:model.history,report:model.report.clone(),maintenance:model.maintenance,
            open:browse::can_open(model),
            stop_first:model.browser.phase==browse::Phase::Closed && (model.observing || model.history.busy()),
            clear:maintenance::can_arm(model),
        },
    })
}
