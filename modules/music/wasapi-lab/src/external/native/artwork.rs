//! Optional, bounded thumbnail read/decode on the existing helper owner.
//! Missing, late, malformed or oversized artwork never fails a status reply.
use super::super::{Artwork,MediaStatus};
use std::time::{Duration,Instant};
use windows::{core::Interface,
    Graphics::Imaging::{BitmapDecoder,BitmapTransform,BitmapPixelFormat,BitmapAlphaMode,
        ExifOrientationMode,ColorManagementMode},
    Media::Control::GlobalSystemMediaTransportControlsSessionMediaProperties as Properties,
    Storage::Streams::IRandomAccessStream,
};

const MAX_ENCODED:u64=4*1024*1024;
const BUDGET:Duration=Duration::from_millis(400);
const RETRY:Duration=Duration::from_secs(30);

struct Entry {
    labels:[String;4],
    at:Instant,
    artwork:Option<Artwork>,
}
#[derive(Default)]
pub(super) struct Cache(Option<Entry>);
impl Cache {
    pub(super) fn clear(&mut self){self.0=None;}
    pub(super) fn get(&mut self,s:&MediaStatus,props:&Properties)->Option<Artwork> {
        let now=Instant::now();self.get_or_load(s,now,||load(props,now+BUDGET))
    }
    fn get_or_load(&mut self,s:&MediaStatus,now:Instant,load:impl FnOnce()->Option<Artwork>)->Option<Artwork> {
        let labels=[s.source.clone(),s.title.clone(),s.artist.clone(),s.album.clone()];
        if let Some(entry)=self.0.as_ref().filter(|e|e.labels==labels && now.checked_duration_since(e.at).is_some_and(|d|d<RETRY)) {
            return entry.artwork.clone();
        }
        // Never show the prior track's image during a missing or failed load.
        self.clear();
        let artwork=load();
        self.0=Some(Entry{labels,at:now,artwork:artwork.clone()});
        artwork
    }
}

// Infer the generated WinRT async-operation type at each call site. A single
// deadline covers open, decoder creation and scaled pixel retrieval. Cancel
// best-effort on expiry, and never wait indefinitely for optional artwork.
// WinRT AsyncStatus: 0 Started, 1 Completed, 2 Canceled, 3 Error.
macro_rules! complete {
    ($operation:expr,$until:expr) => {{
        if Instant::now()>=$until {return None;}
        let op=$operation.ok()?;
        loop {
            if Instant::now()>=$until {let _=op.Cancel();break None;}
            match op.Status().ok()?.0 {
                0=>std::thread::sleep(Duration::from_millis(5)),
                1=>break op.GetResults().ok(),
                _=>break None,
            }
        }
    }};
}

fn load(props:&Properties,until:Instant)->Option<Artwork> {
    let thumbnail=props.Thumbnail().ok()?;
    let stream=complete!(thumbnail.OpenReadAsync(),until)?;
    decode(stream.cast().ok()?,until)
}
fn decode(stream:IRandomAccessStream,until:Instant)->Option<Artwork> {
    let len=stream.Size().ok()?;
    if len==0 || len>MAX_ENCODED{return None;}
    let decoder=complete!(BitmapDecoder::CreateAsync(&stream),until)?;
    let (w,h)=Artwork::fit(decoder.PixelWidth().ok()?,decoder.PixelHeight().ok()?)?;
    let transform=BitmapTransform::new().ok()?;
    transform.SetScaledWidth(u32::from(w)).ok()?;
    transform.SetScaledHeight(u32::from(h)).ok()?;
    // Use source orientation for deterministic dimensions. Album covers are
    // normally square; never guess an EXIF-adjusted allocation size.
    let pixels=complete!(decoder.GetPixelDataTransformedAsync(BitmapPixelFormat::Rgba8,
        BitmapAlphaMode::Straight,&transform,ExifOrientationMode::IgnoreExifOrientation,
        ColorManagementMode::DoNotColorManage),until)?.DetachPixelData().ok()?;
    if pixels.len()!=Artwork::byte_len(w,h)?{return None;}
    Artwork::new(w,h,pixels.to_vec())
}

#[cfg(test)] #[path="artwork_tests.rs"] mod tests;
