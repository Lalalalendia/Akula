use super::{MusicPopup,controller::Controller,layout::{self,Action}};
use super::super::{App,Popup};
use crate::ui::{dialog::{self,DialogAnswer},widgets::Pressed};
use masonry::{app::RenderRoot,core::{ErasedAction,WidgetId}};
use std::time::Instant;
mod tick; mod parking; mod search;

impl App {
    pub(in super::super) fn open_music(&mut self,root:&mut RenderRoot) {
        if self.popup.is_some(){return;}
        let controller=if let Some(controller)=self.music_background.take() {
            self.sync_music_rail(root);controller
        } else {Controller::open(Instant::now())
            .with_history_directory(self.workspace.data_dir.clone())};
        let (layer,ids)=layout::dialog(&controller.model);
        let id=layer.id();
        super::super::ui_actions::mount_modal(root,layer,id);
        self.popup=Some(Popup::Music(Box::new(MusicPopup{layer:id,ids,controller,closing:false})));
    }

    pub(in super::super) fn on_music_action(&mut self,root:&mut RenderRoot,id:WidgetId,action:&ErasedAction,
        mut popup:Box<MusicPopup>)
    {
        if popup.edit_search(root,id,action){self.popup=Some(Popup::Music(popup));return;} let pressed=action.downcast_ref::<Pressed>().is_some();
        let close=(id==popup.layer && action.downcast_ref::<DialogAnswer>()==Some(&DialogAnswer::Cancel))
            || (id==popup.ids.close && pressed);
        if close { if popup.controller.model.maintenance.running() || popup.controller.model.browser.export.busy(){self.popup=Some(Popup::Music(popup));return;}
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
                Action::Background=>{self.park_music(root,popup);return;}
                Action::OpenOfficial=>{crate::system::open_url("https://music.yandex.ru/");}
                Action::Export(format)=>{
                    if popup.controller.model.browser.navigable() {
                        use akula_music_storage::external::report::history::export::Format;
                        let (name,extension)=match format {Format::Csv=>("CSV","csv"),Format::Json=>("JSON","json")};
                        if let Some(path)=rfd::FileDialog::new().add_filter(name,&[extension])
                            .set_file_name(format!("akula-music-history.{extension}")).save_file()
                            && popup.controller.export_history(format,path,Instant::now()) {popup.refresh(root);}
                    }
                }
                Action::Worker(intent)=>{
                    if popup.controller.action(intent,Instant::now()){popup.refresh(root);}
                }
            }
        }
        self.popup=Some(Popup::Music(popup));
    }
}
