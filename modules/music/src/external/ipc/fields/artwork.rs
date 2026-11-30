use super::{Decoder,invalid};
use super::super::super::Artwork;
use std::io;

// Width and height precede tightly packed straight-alpha RGBA pixels.
// The sole absent marker is (0,0); dimensions bound allocation first.
pub(super) fn read(decoder:&mut Decoder<'_>)->io::Result<Option<Artwork>> {
    let w=u16::from_le_bytes(decoder.array()?);
    let h=u16::from_le_bytes(decoder.array()?);
    if (w,h)==(0,0){return Ok(None);}
    let n=Artwork::byte_len(w,h).ok_or_else(||invalid("invalid artwork dimensions"))?;
    let pixels=decoder.bytes(n)?.to_vec();
    Ok(Some(Artwork::new(w,h,pixels).ok_or_else(||invalid("invalid artwork pixels"))?))
}
pub(super) fn write(out:&mut Vec<u8>,art:Option<&Artwork>) {
    let (w,h)=art.map(Artwork::dimensions).unwrap_or((0,0));
    out.extend(w.to_le_bytes());out.extend(h.to_le_bytes());
    if let Some(art)=art{out.extend_from_slice(art.rgba());}
}
