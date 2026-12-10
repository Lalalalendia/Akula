use crate::text::document_bytes::text_from_bytes;
use std::io::Read;
use std::path::Path;

pub const WINDOW_BYTES: usize = 64 * 1024;

fn cut(bytes: &[u8]) -> usize {
    if bytes.len() <= WINDOW_BYTES {
        return bytes.len();
    }
    match bytes[..WINDOW_BYTES].iter().rposition(|&b| b == b'\n') {
        Some(newline) => newline + 1,
        None => (0..=WINDOW_BYTES).rev().find(|&at| bytes[at] & 0xC0 != 0x80).unwrap_or(0),
    }
}

pub fn window(text: &str) -> &str {
    &text[..cut(text.as_bytes())]
}

pub fn read_window(path: &Path) -> std::io::Result<String> {
    let mut bytes = Vec::with_capacity(WINDOW_BYTES + 1);
    std::fs::File::open(path)?.take(WINDOW_BYTES as u64 + 1).read_to_end(&mut bytes)?;
    bytes.truncate(cut(&bytes));
    text_from_bytes(bytes)
}
