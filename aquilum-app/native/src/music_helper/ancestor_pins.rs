//! Hold ordinary ancestor directories against rename/delete through image handoff.
//! Share reads and writes; this is not a protected-volume or drive-map proof.
use super::{check_ancestors, check_path, denied, identity::same_file};
use std::{fs::{File, OpenOptions}, io, os::windows::fs::{MetadataExt, OpenOptionsExt}, path::{Path, PathBuf}};

const SHARE_READ_WRITE: u32 = 3;
const OPEN_REPARSE: u32 = 0x0020_0000;
const BACKUP_SEMANTICS: u32 = 0x0200_0000;
const MAX_ANCESTORS: usize = 128;

fn open_directory(path: &Path) -> io::Result<File> {
    check_path(path, true)?;
    // Actual read access participates in Windows sharing checks. Attribute-only
    // access alone must not be used as a claim of delete exclusion.
    let handle = OpenOptions::new().read(true).share_mode(SHARE_READ_WRITE)
        .custom_flags(OPEN_REPARSE | BACKUP_SEMANTICS).open(path)?;
    let meta = handle.metadata()?;
    if !meta.is_dir() || meta.file_attributes() & 0x400 != 0 {
        return Err(denied("music helper ancestor changed type"));
    }
    check_path(path, true)?;
    Ok(handle)
}

pub(super) struct AncestorPins(Vec<(PathBuf, File)>);
impl AncestorPins {
    pub(super) fn acquire(root: &Path) -> io::Result<Self> {
        check_ancestors(root)?;
        // Open from drive root downwards. The install root itself is pinned
        // separately by admission with its stronger read-only sharing rule.
        let mut paths: Vec<_> = root.ancestors().skip(1).take(MAX_ANCESTORS + 1).collect();
        if paths.len() > MAX_ANCESTORS {
            return Err(denied("music helper ancestor chain too deep"));
        }
        paths.reverse();
        let mut held = Vec::with_capacity(paths.len());
        for path in paths { held.push((path.to_owned(), open_directory(path)?)); }
        let pins = Self(held);
        pins.revalidate()?;
        Ok(pins)
    }
    pub(super) fn revalidate(&self) -> io::Result<()> {
        for (path, held) in &self.0 {
            if !same_file(held, &open_directory(path)?)? {
                return Err(denied("music helper ancestor identity changed"));
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn ancestor_rename_is_denied_but_sibling_writes_work_and_pins_release() {
        let temp = tempfile::tempdir().unwrap();
        let outer = temp.path().join("outer");
        let root = outer.join("install");
        fs::create_dir_all(&root).unwrap();
        let moved = temp.path().join("moved");
        let pins = AncestorPins::acquire(&root).unwrap();
        assert!(fs::rename(&outer, &moved).is_err());
        let sibling = outer.join("unrelated.txt");
        fs::write(&sibling, b"unrelated data").unwrap();
        fs::remove_file(sibling).unwrap();
        pins.revalidate().unwrap();
        drop(pins);
        fs::rename(&outer, &moved).unwrap();
        assert!(moved.join("install").is_dir());
    }

    #[test]
    fn preexisting_delete_access_refuses_ancestor_admission() {
        let temp = tempfile::tempdir().unwrap();
        let outer = temp.path().join("outer");
        let root = outer.join("install");
        fs::create_dir_all(&root).unwrap();
        // An existing DELETE-capable handle is incompatible with a later
        // deny-delete pin, even though its own sharing permits reads.
        let delete = OpenOptions::new().access_mode(0x0001_0000).share_mode(7)
            .custom_flags(OPEN_REPARSE | BACKUP_SEMANTICS).open(&outer).unwrap();
        assert!(AncestorPins::acquire(&root).is_err());
        drop(delete);
        AncestorPins::acquire(&root).unwrap().revalidate().unwrap();
    }
}
