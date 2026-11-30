//! Fixed-length header; reject unknown protocol, direction and oversized body before allocation.
use std::io::{self, Read, Write};

pub const MAX_PAYLOAD: usize = 132 * 1024;
const MAGIC: [u8; 4] = *b"AKM2";
const HEADER: usize = 17;

pub(super) fn invalid(reason: &'static str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, reason)
}

pub(super) fn read_frame(
    reader: &mut impl Read, direction: u8,
) -> io::Result<Option<(u64, Vec<u8>)>> {
    let mut header = [0; HEADER];
    match reader.read_exact(&mut header[..1]) {
        Ok(()) => {}
        Err(e) if e.kind() == io::ErrorKind::UnexpectedEof => return Ok(None),
        Err(e) => return Err(e),
    }
    reader.read_exact(&mut header[1..])?;
    if header[..4] != MAGIC || header[4] != direction {
        return Err(invalid("wrong music IPC magic, version or direction"));
    }
    let id = u64::from_le_bytes(header[5..13].try_into().unwrap());
    let size = u32::from_le_bytes(header[13..17].try_into().unwrap()) as usize;
    if id == 0 || size == 0 || size > MAX_PAYLOAD {
        return Err(invalid("invalid music IPC request id or body size"));
    }
    let mut body = vec![0; size];
    reader.read_exact(&mut body)?;
    Ok(Some((id, body)))
}

pub(super) fn write_frame(
    writer: &mut impl Write, direction: u8, id: u64, body: &[u8],
) -> io::Result<()> {
    if id == 0 || body.is_empty() || body.len() > MAX_PAYLOAD {
        return Err(invalid("invalid music IPC request id or body size"));
    }
    let mut header = [0; HEADER];
    header[..4].copy_from_slice(&MAGIC);
    header[4] = direction;
    header[5..13].copy_from_slice(&id.to_le_bytes());
    header[13..17].copy_from_slice(&(body.len() as u32).to_le_bytes());
    writer.write_all(&header)?;
    writer.write_all(body)?;
    writer.flush()
}
