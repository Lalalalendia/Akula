use akula_music::{TrackKey, playback::{Event, Player, Ticket, Track, pcm::Format}};
use akula_music_wasapi_lab::decode_buffer::{BlockError, DecodedBlock};
use std::num::NonZeroU64;

fn load() -> (Player,Ticket) {
    let mut p=Player::new(NonZeroU64::new(1).unwrap());
    let t=p.replace(vec![Track::new(TrackKey::new("mock","track").unwrap(),10_000).unwrap()],0).unwrap().ticket();
    (p,t)
}
fn bytes(samples:&[i16])->Vec<u8> { samples.iter().flat_map(|x| x.to_le_bytes()).collect() }

#[test]
fn trim_uses_ceil_and_whole_stereo_frames() {
    let (_,t)=load();
    let mut block=DecodedBlock::new(Format::new(8_000,2).unwrap(),t).unwrap();
    block.load_bytes(t,&bytes(&[1,2,3,4,5,6,7,8])).unwrap();
    assert_eq!(block.discard_before(t,0,1_251),Ok(2));
    assert_eq!(block.samples(),&[5,6,7,8]);
}
#[test]
fn exact_boundary_negative_timestamp_and_extremes() {
    let (_,t)=load();
    let mut block=DecodedBlock::new(Format::new(8_000,1).unwrap(),t).unwrap();
    block.load_bytes(t,&bytes(&[1,2,3,4])).unwrap();
    assert_eq!(block.discard_before(t,-2_500,0),Ok(2));
    assert_eq!(block.samples(),&[3,4]);
    assert_eq!(block.discard_before(t,i64::MIN,i64::MAX),Ok(2));
    assert_eq!(block.pending_frames(),0);
    block.load_bytes(t,&bytes(&[9])).unwrap();
    assert_eq!(block.discard_before(t,5_000,4_000),Ok(0));
    assert_eq!(block.samples(),&[9]);
}
#[test]
fn stale_trim_does_not_mutate_pcm() {
    let (mut p,t)=load();
    let mut block=DecodedBlock::new(Format::new(8_000,1).unwrap(),t).unwrap();
    block.load_bytes(t,&bytes(&[1,2,3])).unwrap();
    let newer=p.receive(t,Event::Ready).unwrap().unwrap().ticket();
    assert_eq!(block.discard_before(newer,0,10_000),Err(BlockError::StaleTicket));
    assert_eq!(block.samples(),&[1,2,3]);
}
