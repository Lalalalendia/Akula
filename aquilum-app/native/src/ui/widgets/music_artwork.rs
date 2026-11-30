//! Render only already validated, bounded RGBA from the music helper.
use super::layout::contract::leaf_widget;
use akula_music::external::Artwork;
use crate::ui::{icons::{Icon,Shape},theme,tokens::size};
use masonry::{accesskit::{Node,Role},core::{AccessCtx,MeasureCtx,NewWidget,NoAction,PaintCtx,PropertiesRef,Widget},
    imaging::Painter,kurbo::{Affine,Axis,Point,RoundedRect},layout::{LenReq,Length},
    peniko::{ImageAlphaType,ImageBrush}};

const DISC:Icon=Icon::lucide(&[Shape::Circle{cx:12.0,cy:12.0,r:9.0},
    Shape::Circle{cx:12.0,cy:12.0,r:2.0},Shape::Path("M7 12a5 5 0 0 1 5-5m0 10a5 5 0 0 0 5-5")]);

pub struct MusicArtwork {image:Option<ImageBrush>,label:String,edge:f64}
impl MusicArtwork {
    pub fn new(art:Option<&Artwork>,label:&str)->NewWidget<Self> {
        Self::with_edge(art,label,size::SIZE_32*3.0)
    }
    pub fn compact(art:Option<&Artwork>,label:&str)->NewWidget<Self> {
        Self::with_edge(art,label,size::SIZE_32*1.5)
    }
    fn with_edge(art:Option<&Artwork>,label:&str,edge:f64)->NewWidget<Self> {
        let image=art.and_then(|art|{
            let (w,h)=art.dimensions();
            crate::render::from_rgba(art.rgba().to_vec(),u32::from(w),u32::from(h),ImageAlphaType::Alpha)
        });
        NewWidget::new(Self{image,label:label.into(),edge})
    }
}
impl Widget for MusicArtwork {
    type Action=NoAction;
    fn measure(&mut self,_:&mut MeasureCtx<'_>,_:&PropertiesRef<'_>,_:Axis,_:LenReq,_:Option<Length>)->Length {
        Length::px(self.edge)
    }
    fn paint(&mut self,ctx:&mut PaintCtx<'_>,_:&PropertiesRef<'_>,painter:&mut Painter<'_>) {
        let bounds=ctx.content_box();let t=theme::current();
        painter.fill(RoundedRect::from_rect(bounds,size::ROUNDED_LG),t.bg_surface_overlay).draw();
        if let Some(image)=&self.image {
            let w=f64::from(image.image.width);let h=f64::from(image.image.height);
            let scale=(bounds.width()/w).min(bounds.height()/h);
            if scale>0.0 && scale.is_finite() {
                let origin=Point::new(bounds.center().x-w*scale/2.0,bounds.center().y-h*scale/2.0);
                painter.draw_image(image,Affine::translate(origin.to_vec2())*Affine::scale(scale));
            }
        }else{
            let glyph=size::SIZE_32.min(self.edge*0.65);
            DISC.draw(painter,Point::new(bounds.center().x-glyph/2.0,bounds.center().y-glyph/2.0),
                glyph,1.6,t.icon_muted);
        }
    }
    fn accessibility_role(&self)->Role {Role::Image}
    fn accessibility(&mut self,_:&mut AccessCtx<'_>,_:&PropertiesRef<'_>,node:&mut Node) {
        node.set_label(self.label.clone());
    }
    leaf_widget!();
}
