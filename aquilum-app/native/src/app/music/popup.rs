use super::{MusicPopup,layout::Action};
use super::super::{App,Popup};
use crate::ui::{dialog::{self,DialogAnswer},widgets::Pressed};
use masonry::{app::RenderRoot,core::{ErasedAction,WidgetId}};
use std::time::Instant;
mod tick; mod background_tick; mod parking; mod mini; mod rail; mod search; mod export; mod opening; mod seek; mod catalog; mod refresh;

impl App {
    pub(in super::super) fn on_music_action(&mut self,root:&mut RenderRoot,id:WidgetId,action:&ErasedAction,
        mut popup:Box<MusicPopup>)
    {
        if popup.catalog_action(root,id,action) || popup.seek(root,id,action) || popup.edit_search(root,id,action){self.popup=Some(Popup::Music(popup));return;} let pressed=action.downcast_ref::<Pressed>().is_some();
        let close=(id==popup.layer && action.downcast_ref::<DialogAnswer>()==Some(&DialogAnswer::Cancel))
            || (id==popup.ids.close && pressed);
        if close { if popup.controller.model.maintenance.running() || popup.controller.model.browser.close_blocked(){self.popup=Some(Popup::Music(popup));return;}
            if popup.closing || !popup.controller.history_busy() {
                dialog::close(root,popup.layer);
                return;
            }
            // First close stops sampling and waits asynchronously for acknowledged
            // writes. A second explicit close detaches the bounded drain.
            popup.controller.request_close(Instant::now());
            popup.closing=true;popup.refresh(root);
        } else if !popup.closing && pressed
            && let Some((_,command))=popup.ids.actions.iter().find(|(widget,_)|*widget==id)
        {
            match *command {
                Action::Background|Action::Mini=>{let mini=matches!(*command,Action::Mini);self.park_music(root,popup,mini);return;}
                Action::OpenOfficial|Action::NativeCatalog|Action::Catalog(_)|Action::Collection=>popup.open_navigation(root,*command),
                Action::Export(format)=>popup.export_history(root,format),
                Action::Worker(intent)=>{
                    if popup.controller.action(intent,Instant::now()){popup.refresh(root);}
                }
            }
        }
        self.popup=Some(Popup::Music(popup));
    }
}
