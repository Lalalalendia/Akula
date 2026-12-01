use super::{Frame,Ids,Model,Action,Intent,Control,caption,relative,blocked};
use crate::ui::widgets::{Label,SeekBar};
use masonry::{app::RenderRoot,core::WidgetId};

impl Ids {
    pub(in super::super::super) fn pointer_busy(&self,root:&RenderRoot)->bool{
        root.pointer_capture_target().is_some_and(|id|
            self.seek.is_some_and(|(widget,_)|widget==id) ||
            self.volume_seek.is_some_and(|(widget,_)|widget==id) ||
            self.actions.iter().any(|(widget,_)|*widget==id) ||
            self.pulse.as_ref().is_some_and(|view|view.label==id))
    }

    /// The stable tree is kept during a passive read and on its completion.
    /// The model still owns admission; there is never a second pending command.
    pub(in super::super::super) fn patch(&mut self,root:&mut RenderRoot,model:&Model)->bool{
        let Some(view)=self.pulse.as_mut() else{return false;};
        let Some(frame)=Frame::read(model) else{return false;};
        if frame!=view.frame{return false;}
        let Some(selected)=model.selected.as_ref() else{return false;};
        let busy=!model.idle();
        let s=&selected.status;
        let targets=relative(s);
        let relative_count=self.actions.iter().filter(|(_,a)|matches!(a,
            Action::Worker(Intent::Control(_,Control::SeekMs(_))))).count();
        if relative_count!=targets.len(){return false;}
        let seek=self.seek.map(|(id,_)|id);
        let volume=self.volume_seek.map(|(id,_)|id);
        if !root.has_widget(view.label) ||
            seek.into_iter().chain(volume).any(|id|!root.has_widget(id)) ||
            self.actions.iter().any(|(id,a)|blocked(*a) && !root.has_widget(*id)){return false;}

        // Update absolute targets even if the labels and capabilities did not
        // change. A later click must use the newest reported relative position.
        let mut targets=targets.into_iter();
        for (id,a) in &mut self.actions {
            if let Action::Worker(Intent::Control(_,command @ Control::SeekMs(_)))=a {
                *command=targets.next().expect("validated relative count");
            }
            if view.busy!=busy && blocked(*a){
                root.edit_widget(*id,|mut w|w.ctx.set_disabled(busy));
            }
        }
        let text=caption(s,view.compact,busy);
        root.edit_widget(view.label,|mut w|Label::set_text(&mut w.downcast(),&text));
        if let (Some(id),Some((_,_,position)))=(seek,super::player::seek_window(s)){
            update(root,id,position,busy);
        }
        if let (Some(id),Some(mixer))=(volume,model.mixer.selected.as_ref()){
            update(root,id,u64::from(mixer.status.level.percent())*1000,busy);
        }
        view.busy=busy;
        true
    }
}
fn update(root:&mut RenderRoot,id:WidgetId,position:u64,busy:bool){
    root.edit_widget(id,|mut w|SeekBar::set_sample(&mut w.downcast(),position,busy));
}
