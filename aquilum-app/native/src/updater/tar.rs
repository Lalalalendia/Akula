//! Strict, bounded macOS updater TAR unpacking into a new empty staging tree.
//! This is a cooperating-process safety boundary, not hostile same-UID isolation.
use std::collections::{BTreeMap, HashMap, HashSet};
use std::fs::{self, OpenOptions};
use std::io::{self, Read, Write};
use std::os::unix::fs::{symlink, PermissionsExt};
use std::path::{Path, PathBuf};

const BLOCK: usize = 512;
const MAX_ENTRIES: usize = 40_000;
const MAX_NAME: usize = 4096;
const MAX_PATH_INDEX_BYTES: usize = 64 * 1024 * 1024;
const MAX_DEPTH: usize = 64;
const MAX_FILE: u64 = 256 * 1024 * 1024;
const MAX_TOTAL: u64 = 1024 * 1024 * 1024;
const MAX_EXT: u64 = 16 * 1024;
const MAX_TRAILER: usize = 1024 * 1024;

fn error(message: impl Into<String>) -> String {
    message.into()
}

fn octal(raw: &[u8], field: &str) -> Result<u64, String> {
    if raw.first().is_some_and(|b| b & 0x80 != 0) {
        return Err(error(format!("unsupported base-256 TAR {field}")));
    }
    let bytes = raw
        .iter()
        .copied()
        .skip_while(|b| *b == 0 || *b == b' ')
        .collect::<Vec<_>>();
    let end = bytes
        .iter()
        .position(|b| *b == 0 || *b == b' ')
        .unwrap_or(bytes.len());
    if bytes[end..].iter().any(|b| *b != 0 && *b != b' ') {
        return Err(error(format!("invalid TAR {field} terminator")));
    }
    if end == 0 {
        return Err(error(format!("missing TAR {field}")));
    }
    bytes[..end].iter().try_fold(0u64, |value, b| {
        if !(b'0'..=b'7').contains(b) {
            return Err(error(format!("invalid octal TAR {field}")));
        }
        value
            .checked_mul(8)
            .and_then(|v| v.checked_add((b - b'0') as u64))
            .ok_or_else(|| error(format!("overflowing TAR {field}")))
    })
}

fn header_text(raw: &[u8], field: &str) -> Result<String, String> {
    let end = raw.iter().position(|b| *b == 0).unwrap_or(raw.len());
    let value = std::str::from_utf8(&raw[..end])
        .map_err(|_| error(format!("invalid UTF-8 in TAR {field}")))?;
    Ok(value.to_owned())
}

fn checked_header(header: &[u8; BLOCK]) -> Result<(), String> {
    let expected = octal(&header[148..156], "checksum")?;
    let actual: u64 = header
        .iter()
        .enumerate()
        .map(|(index, byte)| if (148..156).contains(&index) { 32 } else { *byte as u64 })
        .sum();
    if expected != actual {
        return Err(error("invalid TAR header checksum"));
    }
    Ok(())
}

fn next_header(reader: &mut impl Read) -> Result<[u8; BLOCK], String> {
    let mut block = [0u8; BLOCK];
    // Unlike read_exact().is_err(), this distinguishes a missing header
    // from a normal two-block TAR end marker and fails on a partial header.
    if reader.read(&mut block[..1]).map_err(|e| e.to_string())? == 0 {
        return Err(error("TAR ended before two zero terminator blocks"));
    }
    reader
        .read_exact(&mut block[1..])
        .map_err(|_| error("truncated TAR header"))?;
    Ok(block)
}

fn skip_padding(reader: &mut impl Read, len: u64) -> Result<(), String> {
    let padding = (BLOCK as u64 - (len % BLOCK as u64)) % BLOCK as u64;
    let mut bytes = [0u8; BLOCK];
    reader
        .read_exact(&mut bytes[..padding as usize])
        .map_err(|_| error("truncated TAR entry padding"))
}

fn extension(reader: &mut impl Read, size: u64) -> Result<Vec<u8>, String> {
    if size == 0 || size > MAX_EXT {
        return Err(error("invalid or oversized TAR extension"));
    }
    let mut payload = vec![0u8; size as usize];
    reader
        .read_exact(&mut payload)
        .map_err(|_| error("truncated TAR extension"))?;
    skip_padding(reader, size)?;
    Ok(payload)
}

fn long_text(payload: &[u8]) -> Result<String, String> {
    let end = payload.iter().position(|b| *b == 0).unwrap_or(payload.len());
    let value = std::str::from_utf8(&payload[..end])
        .map_err(|_| error("invalid GNU TAR extended filename"))?
        .trim_end_matches('\n');
    if value.is_empty() || value.len() > MAX_NAME {
        return Err(error("empty or oversized GNU TAR filename"));
    }
    Ok(value.to_owned())
}

fn pax(payload: &[u8]) -> Result<(Option<String>, Option<String>), String> {
    let mut pos = 0;
    let (mut path, mut linkpath) = (None, None);
    while pos < payload.len() {
        let remaining = &payload[pos..];
        let space = remaining.iter().position(|b| *b == b' ').ok_or("invalid PAX length")?;
        let count = std::str::from_utf8(&remaining[..space])
            .map_err(|_| error("invalid PAX length"))?
            .parse::<usize>()
            .map_err(|_| error("invalid PAX length"))?;
        if count <= space + 3 || count > remaining.len() {
            return Err(error("invalid PAX record bounds"));
        }
        let record = &remaining[space + 1..count];
        if !record.ends_with(b"\n") {
            return Err(error("unterminated PAX record"));
        }
        let pair = &record[..record.len() - 1];
        let equals = pair.iter().position(|b| *b == b'=').ok_or("invalid PAX field")?;
        let key = std::str::from_utf8(&pair[..equals]).map_err(|_| "invalid PAX key")?;
        let value = std::str::from_utf8(&pair[equals + 1..])
            .map_err(|_| error("invalid PAX value"))?
            .to_owned();
        match key {
            "path" if path.is_none() => path = Some(value),
            "linkpath" if linkpath.is_none() => linkpath = Some(value),
            "path" | "linkpath" => return Err(error("duplicate PAX path override")),
            "size" | "SCHILY.realsize" => return Err(error("PAX size override is forbidden")),
            _ if key.starts_with("GNU.sparse") => return Err(error("sparse TAR is forbidden")),
            _ => {} // Other non-layout PAX metadata is intentionally ignored.
        }
        pos += count;
    }
    Ok((path, linkpath))
}

fn relative_name(name: &str) -> Result<Option<String>, String> {
    if name == "Aquilum.app" || name == "Aquilum.app/" {
        return Ok(None);
    }
    let rest = name
        .strip_prefix("Aquilum.app/")
        .ok_or_else(|| error("TAR entry outside Aquilum.app"))?
        .trim_end_matches('/');
    if rest.is_empty() || rest.len() > MAX_NAME || rest.contains('\\') {
        return Err(error("unsafe TAR path"));
    }
    let parts: Vec<&str> = rest.split('/').collect();
    if parts.len() > MAX_DEPTH
        || parts.iter().any(|part| {
            part.is_empty()
                || *part == "."
                || *part == ".."
                || part.bytes().any(|b| b < 32 || b == 127)
        })
    {
        return Err(error("unsafe TAR path components"));
    }
    Ok(Some(parts.join("/")))
}

fn safe_link(name: &str, target: &str) -> Result<(), String> {
    if target.is_empty()
        || target.starts_with('/')
        || target.contains('\\')
        || target.bytes().any(|b| b == 0 || b < 32 || b == 127)
        || target.len() > MAX_NAME
    {
        return Err(error(format!("unsafe TAR symlink target at {name}")));
    }
    let mut depth = name.split('/').count() - 1;
    for part in target.split('/') {
        match part {
            "" => return Err(error("empty TAR symlink target component")),
            "." => {}
            ".." if depth > 0 => depth -= 1,
            ".." => return Err(error("TAR symlink escapes app bundle")),
            _ => depth += 1,
        }
        if depth > MAX_DEPTH {
            return Err(error("TAR symlink target too deep"));
        }
    }
    Ok(())
}

fn register(
    relative: &str,
    names: &mut HashMap<String, String>,
    explicit: &mut HashSet<String>,
    index_bytes: &mut usize,
) -> Result<(), String> {
    if explicit.contains(relative) {
        return Err(error("duplicate TAR entry"));
    }
    let next = index_bytes
        .checked_add(relative.len())
        .ok_or_else(|| error("TAR path index byte budget overflow"))?;
    if next > MAX_PATH_INDEX_BYTES {
        return Err(error("TAR path index byte budget exceeded"));
    }
    *index_bytes = next;
    explicit.insert(relative.to_owned());
    let mut prefix = String::new();
    for part in relative.split('/') {
        if !prefix.is_empty() {
            prefix.push('/');
        }
        prefix.push_str(part);
        let key = prefix.to_lowercase();
        if let Some(existing) = names.get(&key) {
            if existing != &prefix {
                return Err(error("case-colliding TAR path"));
            }
        } else {
            let next = index_bytes
                .checked_add(key.len())
                .and_then(|sum| sum.checked_add(prefix.len()))
                .ok_or_else(|| error("TAR path index byte budget overflow"))?;
            if next > MAX_PATH_INDEX_BYTES {
                return Err(error("TAR path index byte budget exceeded"));
            }
            *index_bytes = next;
            names.insert(key, prefix.clone());
        }
    }
    Ok(())
}

fn ensure_parent(root: &Path, relative: &str) -> Result<PathBuf, String> {
    let parts: Vec<_> = relative.split('/').collect();
    let mut current = root.to_path_buf();
    for part in &parts[..parts.len() - 1] {
        current.push(part);
        match fs::symlink_metadata(&current) {
            Ok(stat) if stat.file_type().is_dir() && !stat.file_type().is_symlink() => {}
            Ok(_) => return Err(error("TAR parent is not a real directory")),
            Err(e) if e.kind() == io::ErrorKind::NotFound => {
                fs::create_dir(&current).map_err(|e| e.to_string())?;
            }
            Err(e) => return Err(e.to_string()),
        }
    }
    Ok(root.join(relative))
}

fn trailing_zeros(reader: &mut impl Read) -> Result<(), String> {
    let second = next_header(reader)?;
    if second.iter().any(|b| *b != 0) {
        return Err(error("TAR is missing its second zero block"));
    }
    let mut trailing = 0usize;
    let mut buffer = [0u8; 8192];
    loop {
        let n = reader.read(&mut buffer).map_err(|e| e.to_string())?;
        if n == 0 {
            break;
        }
        trailing += n;
        if trailing > MAX_TRAILER || buffer[..n].iter().any(|b| *b != 0) {
            return Err(error("nonzero or excessive TAR trailer"));
        }
    }
    Ok(())
}

struct MemberHeader {
    size: u64,
    mode: u32,
    kind: u8,
}

struct UnpackState {
    headers: usize,
    total: u64,
    names: HashMap<String, String>,
    explicit: HashSet<String>,
    index_bytes: usize,
    dirs: BTreeMap<PathBuf, u32>,
    app_root: PathBuf,
    path_override: Option<String>,
    link_override: Option<String>,
    has_root: bool,
}

impl UnpackState {
    fn new(root: &Path) -> Self {
        Self {
            headers: 0,
            total: 0,
            names: HashMap::new(),
            explicit: HashSet::new(),
            index_bytes: 0,
            dirs: BTreeMap::new(),
            app_root: root.join("Aquilum.app"),
            path_override: None,
            link_override: None,
            has_root: false,
        }
    }

    fn checked_member(&mut self, header: &[u8; BLOCK]) -> Result<MemberHeader, String> {
        checked_header(header)?;
        self.headers += 1;
        if self.headers > MAX_ENTRIES {
            return Err(error("too many TAR entries"));
        }
        let size = octal(&header[124..136], "size")?;
        let raw_mode = octal(&header[100..108], "mode")?;
        if raw_mode > 0o777 {
            return Err(error("privileged or unsupported TAR permission bits"));
        }
        let mode = raw_mode as u32;
        let kind = header[156];
        Ok(MemberHeader { size, mode, kind })
    }

    fn set_pax_overrides(&mut self, path: Option<String>, link: Option<String>) -> Result<(), String> {
        if let Some(path) = path {
            if self.path_override.replace(path).is_some() {
                return Err(error("ambiguous PAX filename"));
            }
        }
        if let Some(link) = link {
            if self.link_override.replace(link).is_some() {
                return Err(error("ambiguous PAX linkpath"));
            }
        }
        Ok(())
    }

    fn consume_extension(&mut self, reader: &mut impl Read, kind: u8, size: u64) -> Result<bool, String> {
        match kind {
            b'L' | b'K' => {
                let value = long_text(&extension(reader, size)?)?;
                let slot = if kind == b'L' { &mut self.path_override } else { &mut self.link_override };
                if slot.replace(value).is_some() {
                    return Err(error("ambiguous GNU TAR path extension"));
                }
            }
            b'x' => {
                let (path, link) = pax(&extension(reader, size)?)?;
                self.set_pax_overrides(path, link)?;
            }
            b'g' => {
                let (path, link) = pax(&extension(reader, size)?)?;
                if path.is_some() || link.is_some() {
                    return Err(error("global PAX path overrides are unsupported"));
                }
            }
            b'0' | 0 | b'5' | b'2' => return Ok(false),
            _ => return Err(error("unsupported TAR member type")),
        }
        Ok(true)
    }

    fn member_names(&mut self, header: &[u8; BLOCK]) -> Result<(String, String), String> {
        let prefix = header_text(&header[345..500], "prefix")?;
        let name = header_text(&header[0..100], "filename")?;
        let header_name = if prefix.is_empty() {
            name
        } else {
            format!("{prefix}/{name}")
        };
        let actual_name = self.path_override.take().unwrap_or(header_name);
        let link = self.link_override
            .take()
            .unwrap_or(header_text(&header[157..257], "linkname")?);
        Ok((actual_name, link))
    }

    fn materialize_member(&mut self, reader: &mut impl Read, header: &[u8; BLOCK], member: MemberHeader) -> Result<(), String> {
        let MemberHeader { size, mode, kind } = member;
        let (actual_name, link) = self.member_names(header)?;
        let relative = relative_name(&actual_name)?;
        let Some(relative) = relative else {
            return self.write_root(kind, size, mode);
        };
        if !self.has_root {
            return Err(error("TAR app entries must follow the bundle root"));
        }
        register(&relative, &mut self.names, &mut self.explicit, &mut self.index_bytes)?;
        let target = ensure_parent(&self.app_root, &relative)?;
        match kind {
            b'5' => self.write_directory(target, size, mode)?,
            b'2' => {
                if size != 0 {
                    return Err(error("TAR symlink cannot have file payload"));
                }
                safe_link(&relative, &link)?;
                symlink(&link, &target).map_err(|e| e.to_string())?;
            }
            _ => self.write_regular(reader, &target, size, mode)?,
        }
        skip_padding(reader, size)?;
        Ok(())
    }

    fn write_root(&mut self, kind: u8, size: u64, mode: u32) -> Result<(), String> {
        if kind != b'5' || size != 0 || self.has_root {
            return Err(error("invalid or repeated TAR bundle root"));
        }
        self.has_root = true;
        fs::create_dir(&self.app_root).map_err(|e| e.to_string())?;
        self.dirs.insert(self.app_root.clone(), mode);
        Ok(())
    }

    fn write_directory(&mut self, target: PathBuf, size: u64, mode: u32) -> Result<(), String> {
        if size != 0 {
            return Err(error("TAR directory has nonzero payload"));
        }
        match fs::symlink_metadata(&target) {
            Ok(stat) if stat.is_dir() && !stat.file_type().is_symlink() => {}
            Ok(_) => return Err(error("TAR directory conflicts with existing entry")),
            Err(e) if e.kind() == io::ErrorKind::NotFound => {
                fs::create_dir(&target).map_err(|e| e.to_string())?;
            }
            Err(e) => return Err(e.to_string()),
        }
        self.dirs.insert(target, mode);
        Ok(())
    }

    fn write_regular(&mut self, reader: &mut impl Read, target: &Path, size: u64, mode: u32) -> Result<(), String> {
        if size > MAX_FILE {
            return Err(error("oversized TAR file"));
        }
        self.total = self.total
            .checked_add(size)
            .ok_or_else(|| error("TAR size overflow"))?;
        if self.total > MAX_TOTAL {
            return Err(error("TAR archive exceeds extraction budget"));
        }
        let mut file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(target)
            .map_err(|e| e.to_string())?;
        let copied = io::copy(&mut (&mut *reader).take(size), &mut file)
            .map_err(|e| e.to_string())?;
        if copied != size {
            return Err(error("truncated TAR file body"));
        }
        file.flush().map_err(|e| e.to_string())?;
        file.set_permissions(fs::Permissions::from_mode(mode))
            .map_err(|e| e.to_string())?;
        Ok(())
    }

    fn finish(self) -> Result<(), String> {
        if !self.has_root {
            return Err(error("missing Aquilum.app TAR root directory"));
        }
        for essential in ["Contents/Info.plist", "Contents/MacOS/aquilum-app"] {
            if !self.explicit.contains(essential) {
                return Err(error(format!("missing essential macOS bundle member: {essential}")));
            }
            let metadata = fs::symlink_metadata(self.app_root.join(essential))
                .map_err(|e| e.to_string())?;
            if !metadata.file_type().is_file() {
                return Err(error(format!("essential macOS bundle member is not a regular file: {essential}")));
            }
        }
        // Delay restrictive directory permissions until all children exist.
        let mut dirs: Vec<_> = self.dirs.into_iter().collect();
        dirs.sort_by_key(|(path, _)| std::cmp::Reverse(path.components().count()));
        for (path, mode) in dirs {
            fs::set_permissions(path, fs::Permissions::from_mode(mode))
                .map_err(|e| e.to_string())?;
        }
        Ok(())
    }
}

/// Only accepts a complete, bounded archive whose every path stays in
/// Aquilum.app. The caller must own an empty, dedicated staging directory.
pub(super) fn unpack(mut reader: impl Read, root: &Path) -> Result<(), String> {
    let root_metadata = fs::symlink_metadata(root).map_err(|e| e.to_string())?;
    if !root_metadata.is_dir() || root_metadata.file_type().is_symlink() {
        return Err(error("updater staging root must be a real directory"));
    }
    if fs::read_dir(root).map_err(|e| e.to_string())?.next().is_some() {
        return Err(error("updater staging root must be empty"));
    }

    let mut state = UnpackState::new(root);
    loop {
        let header = next_header(&mut reader)?;
        if header.iter().all(|b| *b == 0) {
            if state.path_override.is_some() || state.link_override.is_some() {
                return Err(error("unconsumed TAR path extension"));
            }
            trailing_zeros(&mut reader)?;
            break;
        }
        let member = state.checked_member(&header)?;
        if state.consume_extension(&mut reader, member.kind, member.size)? {
            continue;
        }
        state.materialize_member(&mut reader, &header, member)?;
    }
    state.finish()
}

#[cfg(test)]
#[path = "tar_tests.rs"]
mod tests;
