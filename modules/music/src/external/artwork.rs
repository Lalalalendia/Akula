//! Small, validated display-only RGBA thumbnail. No encoded image decoder,
//! OS dependency, network reference or persistent storage in the portable core.
use std::{fmt,sync::Arc};

#[derive(Clone,Eq,PartialEq)]
pub struct Artwork {width:u16,height:u16,rgba:Arc<[u8]>}
impl Artwork {
    pub const MAX_EDGE:u16=128;
    pub const MAX_SOURCE_EDGE:u32=2048;
    pub fn byte_len(width:u16,height:u16)->Option<usize> {
        if width==0 || height==0 || width>Self::MAX_EDGE || height>Self::MAX_EDGE{return None;}
        Some(usize::from(width)*usize::from(height)*4)
    }
    pub fn new(width:u16,height:u16,rgba:Vec<u8>)->Option<Self> {
        (Self::byte_len(width,height)?==rgba.len()).then(||Self{width,height,rgba:rgba.into()})
    }
    pub fn dimensions(&self)->(u16,u16){(self.width,self.height)}
    pub fn rgba(&self)->&[u8]{&self.rgba}
    /// Preserve aspect ratio, never upscale, reject excessive source pixels.
    pub fn fit(width:u32,height:u32)->Option<(u16,u16)> {
        let longest=width.max(height);
        if width==0 || height==0 || longest>Self::MAX_SOURCE_EDGE{return None;}
        let limit=u32::from(Self::MAX_EDGE).min(longest);
        let edge=|v:u32|((v*limit+longest/2)/longest).max(1) as u16;
        Some((edge(width),edge(height)))
    }
}
// The diagnostic console prints MediaStatus. Never dump artwork pixels.
impl fmt::Debug for Artwork {
    fn fmt(&self,f:&mut fmt::Formatter<'_>)->fmt::Result {
        f.debug_struct("Artwork").field("width",&self.width).field("height",&self.height).finish_non_exhaustive()
    }
}
