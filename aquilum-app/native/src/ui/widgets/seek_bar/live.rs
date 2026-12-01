use super::SeekBar;
use masonry::core::WidgetMut;

impl SeekBar {
    /// Update the reported value without replacing the widget. Temporary
    /// request-busy state is not a loss of keyboard focus or authorization.
    pub(crate) fn set_sample(this:&mut WidgetMut<'_,Self>,position:u64,busy:bool) {
        let w=&mut this.widget;
        let pos=position.clamp(w.lo,w.hi);
        if w.pos==pos && w.busy==busy{return;}
        w.pos=pos;
        if busy{w.press.down=false;}
        w.busy=busy;
        this.ctx.request_paint_only();
        this.ctx.request_accessibility_update();
    }
}
