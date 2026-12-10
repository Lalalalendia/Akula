//! Shared raw document hashing and UTF-8/line-ending conversion; no mutation authority.
use std::fs;
use std::io::ErrorKind;
use std::path::Path;

pub fn hash_bytes(bytes: &[u8]) -> String {
    blake3::hash(bytes).to_hex().to_string()
}

pub fn normalize_line_endings_in_place(bytes: &mut [u8]) -> usize {
    let Some(mut read) = memchr::memchr(b'\r', bytes) else {
        return bytes.len();
    };
    let mut write = read;
    while read < bytes.len() {
        bytes[write] = b'\n';
        write += 1;
        read += 1 + usize::from(bytes.get(read + 1) == Some(&b'\n'));
        let next = memchr::memchr(b'\r', &bytes[read..]).map_or(bytes.len(), |at| read + at);
        bytes.copy_within(read..next, write);
        write += next - read;
        read = next;
    }
    write
}

pub fn text_from_bytes(mut bytes: Vec<u8>) -> std::io::Result<String> {
    let kept = normalize_line_endings_in_place(&mut bytes);
    bytes.truncate(kept);
    String::from_utf8(bytes).map_err(|error| std::io::Error::new(ErrorKind::InvalidData, error))
}

pub fn normalize_line_endings(content: String) -> String {
    text_from_bytes(content.into_bytes()).expect("line endings are ASCII, so the text stays UTF-8")
}

pub fn read_text(path: &Path) -> std::io::Result<String> {
    text_from_bytes(fs::read(path)?)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn raw_hash_and_normalized_text_remain_distinct() {
        let raw = "a\r\nРусский\rb\n😀".as_bytes();
        let normalized = "a\nРусский\nb\n😀";
        assert_eq!(text_from_bytes(raw.to_vec()).unwrap(), normalized);
        assert_eq!(normalize_line_endings(String::from_utf8(raw.to_vec()).unwrap()), normalized);
        assert_eq!(hash_bytes(raw), blake3::hash(raw).to_hex().to_string());
        assert_ne!(hash_bytes(raw), hash_bytes(normalized.as_bytes()));
        assert_eq!(crate::files::document::hash_bytes(raw), hash_bytes(raw));
    }

    #[test]
    fn invalid_utf8_and_missing_files_keep_io_error_kinds() {
        assert_eq!(text_from_bytes(vec![0xff, b'\r', b'\n']).unwrap_err().kind(), ErrorKind::InvalidData);
        let temp = tempfile::tempdir().unwrap();
        let path = temp.path().join("note.md");
        assert_eq!(read_text(&path).unwrap_err().kind(), ErrorKind::NotFound);
        fs::write(&path, b"one\r\ntwo\r").unwrap();
        assert_eq!(read_text(&path).unwrap(), "one\ntwo\n");
    }
}
