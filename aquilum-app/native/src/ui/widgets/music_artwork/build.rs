use super::MusicArtwork;
use akula_music::external::Artwork;
use crate::ui::tokens::size;
use masonry::{core::NewWidget,peniko::ImageAlphaType};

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
