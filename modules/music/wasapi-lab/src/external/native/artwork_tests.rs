use super::*;
use super::super::Apartment;
use akula_music::external::Capabilities;
use windows::Storage::Streams::{DataWriter,InMemoryRandomAccessStream};

fn status(title:&str)->MediaStatus {
    MediaStatus{source:"app".into(),title:title.into(),artist:"a".into(),album:"b".into(),
        playback:"paused",position_ticks:0,min_seek_ticks:0,max_seek_ticks:100_000,
        capabilities:Capabilities::default(),track_timing:None,artwork:None,modes:Default::default()}
}
#[test]
fn artwork_cache_never_carries_previous_metadata_and_retries_absence() {
    let mut cache=Cache::default();let now=Instant::now();
    let a=status("a");let b=status("b");
    let art=Artwork::new(1,1,vec![255,0,0,255]).unwrap();
    assert_eq!(cache.get_or_load(&a,now,||Some(art.clone())),Some(art.clone()));
    assert_eq!(cache.get_or_load(&a,now+Duration::from_secs(3),||panic!("cached")),Some(art.clone()));
    assert!(cache.get_or_load(&b,now+Duration::from_secs(4),||None).is_none());
    assert!(cache.get_or_load(&b,now+Duration::from_secs(5),||panic!("negative cache")).is_none());
    assert_eq!(cache.get_or_load(&b,now+Duration::from_secs(34),||Some(art.clone())),Some(art));
    cache.clear();assert!(cache.get_or_load(&b,now+Duration::from_secs(35),||None).is_none());
}

#[test]
fn actual_windows_decoder_returns_bounded_rgba_or_no_artwork() {
    let _apartment=Apartment::enter().unwrap();
    // Two pixels (red, green), bottom-up uncompressed 24-bit BMP, padded row.
    let mut bmp=vec![0u8;62];
    bmp[..2].copy_from_slice(b"BM");
    bmp[2..6].copy_from_slice(&62u32.to_le_bytes());
    bmp[10..14].copy_from_slice(&54u32.to_le_bytes());
    bmp[14..18].copy_from_slice(&40u32.to_le_bytes());
    bmp[18..22].copy_from_slice(&2i32.to_le_bytes());
    bmp[22..26].copy_from_slice(&1i32.to_le_bytes());
    bmp[26..28].copy_from_slice(&1u16.to_le_bytes());
    bmp[28..30].copy_from_slice(&24u16.to_le_bytes());
    bmp[34..38].copy_from_slice(&8u32.to_le_bytes());
    bmp[54..62].copy_from_slice(&[0,0,255,0,255,0,0,0]);
    let stream=InMemoryRandomAccessStream::new().unwrap();
    let output=stream.GetOutputStreamAt(0).unwrap();
    let writer=DataWriter::CreateDataWriter(&output).unwrap();
    writer.WriteBytes(&bmp).unwrap();
    assert_eq!(writer.StoreAsync().unwrap().join().unwrap(),62);
    writer.FlushAsync().unwrap().join().unwrap();
    let _=writer.DetachStream().unwrap();
    stream.Seek(0).unwrap();
    let raw:IRandomAccessStream=stream.cast().unwrap();
    // Give the real cold codec witness a wider bound than the UI's optional
    // budget; the production timeout behavior is independently exercised.
    let art=decode(raw.clone(),Instant::now()+Duration::from_secs(5)).unwrap();
    assert_eq!(art.dimensions(),(2,1));
    assert_eq!(art.rgba(),[255,0,0,255,0,255,0,255]);
    assert!(decode(raw,Instant::now()).is_none());
    let empty:IRandomAccessStream=InMemoryRandomAccessStream::new().unwrap().cast().unwrap();
    assert!(decode(empty,Instant::now()+Duration::from_secs(5)).is_none());
}
