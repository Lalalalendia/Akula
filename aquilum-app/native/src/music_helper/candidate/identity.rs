use crate::admission::ImageIdentity;
use std::io;

pub(super) fn parse(text:&str)->io::Result<ImageIdentity> {
    let invalid=||io::Error::new(io::ErrorKind::InvalidData,"invalid embedded music helper identity");
    let (size,digest)=text.split_once(':').ok_or_else(invalid)?;
    let bytes=size.parse::<u64>().map_err(|_|invalid())?;
    if size!=bytes.to_string() || !(64..=128*1024*1024).contains(&bytes)
        || digest.len()!=64 || !digest.bytes().all(|b|b.is_ascii_digit() || (b'a'..=b'f').contains(&b)) {
        return Err(invalid());
    }
    let mut sha256=[0u8;32];
    for (n,out) in sha256.iter_mut().enumerate() {
        *out=u8::from_str_radix(&digest[n*2..n*2+2],16).map_err(|_|invalid())?;
    }
    Ok(ImageIdentity{bytes,sha256})
}
