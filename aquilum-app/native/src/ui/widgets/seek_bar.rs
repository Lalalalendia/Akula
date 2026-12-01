//! Commit a seek once on release; no network/media calls or drag-event queue.
use super::{Press,layout::contract::leaf_widget}; mod live;
use crate::ui::{theme,tokens::size};
use masonry::{accesskit::{Action,Node,Role},core::{AccessCtx,AccessEvent,EventCtx,MeasureCtx,NewWidget,
    PaintCtx,PointerEvent,PropertiesMut,PropertiesRef,TextEvent,Widget},
    imaging::Painter,kurbo::{Axis,Circle,Point,Rect,RoundedRect,Stroke},layout::{LenReq,Length}};

#[derive(Debug)]
pub struct SeekTo(pub u64);

pub struct SeekBar {
    label:String,lo:u64,hi:u64,pos:u64,enabled:bool,busy:bool,press:Press,
}
impl SeekBar {
    pub fn new(label:&str,lo:u64,hi:u64,pos:u64,enabled:bool)->NewWidget<Self> {
        NewWidget::new(Self{label:label.into(),lo,hi,pos,enabled,busy:false,press:Press::default()})
    }
    fn track(bounds:Rect)->(f64,f64,f64) {
        let pad=(size::SIZE_12/2.0).min(bounds.width().max(0.0)/2.0);
        (bounds.x0+pad,bounds.x1-pad,bounds.center().y)
    }
    fn target(&self,x:f64,bounds:Rect)->Option<u64> {
        let (lo,hi,_)=Self::track(bounds);
        if !x.is_finite() || hi<=lo || self.hi<=self.lo{return None;}
        let fraction=((x-lo)/(hi-lo)).clamp(0.0,1.0);
        Some(self.lo+((self.hi-self.lo) as f64*fraction).round() as u64)
    }
    fn submit(&self,ctx:&mut EventCtx<'_>,value:u64) {
        if self.enabled && !self.busy && !ctx.is_disabled() && value!=self.pos && (self.lo..=self.hi).contains(&value) {
            ctx.submit_action::<SeekTo>(SeekTo(value));
        }
    }
}
impl Widget for SeekBar {
    type Action=SeekTo;
    fn on_pointer_event(&mut self,ctx:&mut EventCtx<'_>,_:&mut PropertiesMut<'_>,event:&PointerEvent) {
        if !self.enabled || self.busy || ctx.is_disabled(){return;}
        if matches!(event,PointerEvent::Down(e) if e.button==Some(masonry::core::PointerButton::Primary)) {ctx.request_focus();}
        if let Some(released)=self.press.click(ctx,event) {
            let x=ctx.local_position(released.state.position).x;
            if let Some(target)=self.target(x,ctx.content_box()){self.submit(ctx,target);}
        }
    }
    fn on_text_event(&mut self,ctx:&mut EventCtx<'_>,_:&mut PropertiesMut<'_>,event:&TextEvent) {
        use masonry::core::keyboard::{Key,KeyState,NamedKey};
        let TextEvent::Keyboard(k)=event else{return;};
        if !self.enabled || self.busy || k.state!=KeyState::Down{return;}
        let target=match &k.key {
            Key::Named(NamedKey::ArrowRight|NamedKey::ArrowUp)=>self.pos.saturating_add(5000).min(self.hi),
            Key::Named(NamedKey::ArrowLeft|NamedKey::ArrowDown)=>self.pos.saturating_sub(5000).max(self.lo),
            Key::Named(NamedKey::Home)=>self.lo,Key::Named(NamedKey::End)=>self.hi,_=>return,
        };
        self.submit(ctx,target);ctx.set_handled();
    }
    fn on_access_event(&mut self,ctx:&mut EventCtx<'_>,_:&mut PropertiesMut<'_>,event:&AccessEvent) {
        let value=match event.action {
            Action::Increment=>self.pos.saturating_add(5000).min(self.hi),
            Action::Decrement=>self.pos.saturating_sub(5000).max(self.lo),_=>return,
        };
        self.submit(ctx,value);
    }
    fn accepts_focus(&self)->bool {self.enabled}
    fn measure(&mut self,_:&mut MeasureCtx<'_>,_:&PropertiesRef<'_>,axis:Axis,request:LenReq,_:Option<Length>)->Length {
        match axis {
            Axis::Horizontal=>match request {LenReq::FitContent(space)=>space,_=>Length::px(size::SIZE_128)},
            Axis::Vertical=>Length::px(size::SIZE_24),
        }
    }
    fn paint(&mut self,ctx:&mut PaintCtx<'_>,_:&PropertiesRef<'_>,painter:&mut Painter<'_>) {
        let theme=theme::current();
        let bounds=ctx.content_box();
        let (x0,x1,y)=Self::track(bounds);
        if x1<=x0{return;}
        let half=size::UNIT_3/2.0;
        painter.fill(RoundedRect::new(x0,y-half,x1,y+half,size::ROUNDED_SM),theme.bg_surface_overlay).draw();
        let share=self.pos.saturating_sub(self.lo) as f64/(self.hi.saturating_sub(self.lo).max(1) as f64);
        let x=x0+(x1-x0)*share.clamp(0.0,1.0);
        let color=if self.enabled && !self.busy{theme.text_accent}else{theme.icon_muted};
        if x>x0 {painter.fill(RoundedRect::new(x0,y-half,x,y+half,size::ROUNDED_SM),color).draw();}
        painter.fill(Circle::new(Point::new(x,y),size::SIZE_12/2.0),color).draw();
        if self.enabled && ctx.is_focus_target() {
            let ring=RoundedRect::from_rect(bounds,size::ROUNDED_SM);
            painter.stroke(&ring,&Stroke::new(size::BORDER_1),theme.text_accent).draw();
        }
    }
    fn accessibility_role(&self)->Role {Role::Slider}
    fn accessibility(&mut self,_:&mut AccessCtx<'_>,_:&PropertiesRef<'_>,node:&mut Node) {
        node.set_label(self.label.clone());
        node.set_numeric_value(self.pos as f64/1000.0);
        node.set_min_numeric_value(self.lo as f64/1000.0);
        node.set_max_numeric_value(self.hi as f64/1000.0);
        node.set_numeric_value_step(5.0);
        if self.enabled && !self.busy {node.add_action(Action::Increment);node.add_action(Action::Decrement);}
    }
    leaf_widget!();
}
