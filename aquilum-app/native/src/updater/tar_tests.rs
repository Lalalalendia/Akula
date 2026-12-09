    use super::{unpack, MAX_FILE};
    use std::fs;
    use std::io::Cursor;
    use std::path::PathBuf;
    use std::sync::atomic::{AtomicU64, Ordering};

    static COUNTER: AtomicU64 = AtomicU64::new(0);

    struct Stage(PathBuf);

    impl Stage {
        fn new() -> Self {
            let id = COUNTER.fetch_add(1, Ordering::Relaxed);
            let path = std::env::temp_dir().join(format!(
                "akula-tar-security-test-{}-{id}", std::process::id()
            ));
            fs::create_dir(&path).expect("test staging directory");
            Self(path)
        }
    }

    impl Drop for Stage {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn octal(block: &mut [u8], number: u64) {
        let digits = format!("{number:0width$o}", width = block.len() - 1);
        assert!(digits.len() < block.len());
        block.fill(0);
        block[..digits.len()].copy_from_slice(digits.as_bytes());
    }

    fn header(name: &str, kind: u8, size: u64, mode: u32, target: &str) -> [u8; 512] {
        let mut h = [0u8; 512];
        assert!(name.len() <= 100);
        assert!(target.len() <= 100);
        h[..name.len()].copy_from_slice(name.as_bytes());
        octal(&mut h[100..108], mode as u64);
        octal(&mut h[108..116], 0);
        octal(&mut h[116..124], 0);
        octal(&mut h[124..136], size);
        octal(&mut h[136..148], 0);
        h[156] = kind;
        h[157..157 + target.len()].copy_from_slice(target.as_bytes());
        h[257..263].copy_from_slice(b"ustar\0");
        h[148..156].fill(b' ');
        let sum: u64 = h.iter().map(|b| *b as u64).sum();
        let checksum = format!("{sum:06o}\0 ");
        assert_eq!(checksum.len(), 8);
        h[148..156].copy_from_slice(checksum.as_bytes());
        h
    }

    fn push(out: &mut Vec<u8>, name: &str, kind: u8, body: &[u8], target: &str) {
        let mode = if kind == b'5' { 0o755 } else { 0o644 };
        let size = if matches!(kind, b'0' | 0 | b'L' | b'K' | b'x') {
            body.len() as u64
        } else {
            0
        };
        out.extend_from_slice(&header(name, kind, size, mode, target));
        out.extend_from_slice(body);
        out.extend(std::iter::repeat_n(0u8, (512 - body.len() % 512) % 512));
    }

    fn root(out: &mut Vec<u8>) {
        push(out, "Aquilum.app/", b'5', b"", "");
        push(out, "Aquilum.app/Contents/", b'5', b"", "");
        push(out, "Aquilum.app/Contents/MacOS/", b'5', b"", "");
    }

    fn files(out: &mut Vec<u8>) {
        push(out, "Aquilum.app/Contents/Info.plist", b'0', b"plist", "");
        push(
            out,
            "Aquilum.app/Contents/MacOS/aquilum-app",
            b'0',
            b"binary bytes",
            "",
        );
    }

    fn finish(out: &mut Vec<u8>) {
        out.extend(std::iter::repeat_n(0u8, 1024));
    }

    fn good() -> Vec<u8> {
        let mut tar = Vec::new();
        root(&mut tar);
        files(&mut tar);
        finish(&mut tar);
        tar
    }

    fn rejects(tar: Vec<u8>, expected: &str) {
        let stage = Stage::new();
        let problem = unpack(Cursor::new(tar), &stage.0).expect_err("must refuse archive");
        assert!(
            problem.contains(expected),
            "expected {expected:?}, received {problem:?}"
        );
    }

    #[test]
    fn writes_only_the_expected_bundle() {
        let stage = Stage::new();
        unpack(Cursor::new(good()), &stage.0).unwrap();
        assert_eq!(
            fs::read(stage.0.join("Aquilum.app/Contents/MacOS/aquilum-app")).unwrap(),
            b"binary bytes"
        );
        assert!(!stage.0.join("Contents").exists());
    }

    #[test]
    fn rejects_a_partial_header() {
        rejects(good()[..32].to_vec(), "truncated TAR header");
    }

    #[test]
    fn rejects_a_missing_end_marker() {
        let mut tar = good();
        tar.truncate(tar.len() - 1024);
        rejects(tar, "before two zero terminator");
    }

    #[test]
    fn rejects_truncated_file_data() {
        let mut tar = Vec::new();
        root(&mut tar);
        tar.extend_from_slice(&header(
            "Aquilum.app/Contents/Info.plist",
            b'0',
            400,
            0o644,
            "",
        ));
        tar.extend_from_slice(b"partial");
        rejects(tar, "truncated TAR file body");
    }

    #[test]
    fn rejects_invalid_header_checksum() {
        let mut tar = good();
        tar[100] ^= 1;
        rejects(tar, "checksum");
    }

    #[test]
    fn rejects_parent_directory_traversal() {
        let mut tar = Vec::new();
        root(&mut tar);
        push(&mut tar, "Aquilum.app/../outside", b'0', b"bad", "");
        files(&mut tar);
        finish(&mut tar);
        rejects(tar, "unsafe TAR path");
    }

    #[test]
    fn rejects_out_of_bundle_file() {
        let mut tar = Vec::new();
        root(&mut tar);
        push(&mut tar, "Another.app/evil", b'0', b"bad", "");
        files(&mut tar);
        finish(&mut tar);
        rejects(tar, "outside Aquilum.app");
    }

    #[test]
    fn rejects_symlink_escape() {
        let mut tar = Vec::new();
        root(&mut tar);
        push(&mut tar, "Aquilum.app/escape", b'2', b"", "../../outside");
        files(&mut tar);
        finish(&mut tar);
        rejects(tar, "symlink escapes");
    }

    #[test]
    fn rejects_writing_through_symlink_parent() {
        let mut tar = Vec::new();
        root(&mut tar);
        push(&mut tar, "Aquilum.app/alias", b'2', b"", "Contents");
        push(&mut tar, "Aquilum.app/alias/escape", b'0', b"bad", "");
        files(&mut tar);
        finish(&mut tar);
        rejects(tar, "not a real directory");
    }

    #[test]
    fn rejects_duplicate_entry() {
        let mut tar = Vec::new();
        root(&mut tar);
        push(&mut tar, "Aquilum.app/Contents/Info.plist", b'0', b"a", "");
        push(&mut tar, "Aquilum.app/Contents/Info.plist", b'0', b"b", "");
        files(&mut tar);
        finish(&mut tar);
        rejects(tar, "duplicate TAR entry");
    }

    #[test]
    fn rejects_case_collisions() {
        let mut tar = Vec::new();
        root(&mut tar);
        push(&mut tar, "Aquilum.app/contents/Info.plist", b'0', b"bad", "");
        files(&mut tar);
        finish(&mut tar);
        rejects(tar, "case-colliding");
    }

    #[test]
    fn rejects_hard_links() {
        let mut tar = Vec::new();
        root(&mut tar);
        push(
            &mut tar,
            "Aquilum.app/hardlink",
            b'1',
            b"",
            "Aquilum.app/Contents/Info.plist",
        );
        files(&mut tar);
        finish(&mut tar);
        rejects(tar, "unsupported TAR member");
    }

    #[test]
    fn rejects_huge_file_length_before_reading() {
        let mut tar = Vec::new();
        root(&mut tar);
        tar.extend_from_slice(&header(
            "Aquilum.app/Contents/Info.plist",
            b'0',
            MAX_FILE + 1,
            0o644,
            "",
        ));
        rejects(tar, "oversized TAR file");
    }

    #[test]
    fn rejects_nonzero_trailing_data() {
        let mut tar = good();
        tar.extend_from_slice(b"smuggled bytes");
        rejects(tar, "nonzero or excessive TAR trailer");
    }

    #[test]
    fn rejects_staging_directory_with_existing_contents() {
        let stage = Stage::new();
        fs::write(stage.0.join("already-present"), b"do not overwrite").unwrap();
        let problem = unpack(Cursor::new(good()), &stage.0).unwrap_err();
        assert!(problem.contains("must be empty"));
        assert_eq!(
            fs::read(stage.0.join("already-present")).unwrap(),
            b"do not overwrite"
        );
    }

    #[test]
    fn accepts_safe_internal_symlink() {
        let mut tar = Vec::new();
        root(&mut tar);
        push(&mut tar, "Aquilum.app/Contents/Copy", b'2', b"", "Info.plist");
        files(&mut tar);
        finish(&mut tar);
        let stage = Stage::new();
        unpack(Cursor::new(tar), &stage.0).unwrap();
        assert_eq!(
            fs::read_link(stage.0.join("Aquilum.app/Contents/Copy")).unwrap(),
            std::path::Path::new("Info.plist")
        );
    }

    #[test]
    fn accepts_bounded_gnu_long_filename() {
        let mut tar = Vec::new();
        root(&mut tar);
        push(&mut tar, "Aquilum.app/Contents/Resources/", b'5', b"", "");
        let name = format!("Aquilum.app/Contents/Resources/{}", "a".repeat(150));
        let mut payload = name.as_bytes().to_vec();
        payload.push(0);
        push(&mut tar, "././@LongLink", b'L', &payload, "");
        push(
            &mut tar,
            "Aquilum.app/Contents/Resources/placeholder",
            b'0',
            b"long name file",
            "",
        );
        files(&mut tar);
        finish(&mut tar);
        let stage = Stage::new();
        unpack(Cursor::new(tar), &stage.0).unwrap();
        assert_eq!(fs::read(stage.0.join(name)).unwrap(), b"long name file");
    }

    fn pax_record(data: &str) -> Vec<u8> {
        let mut len = data.len() + 2;
        loop {
            let result = format!("{len} {data}");
            if result.len() == len {
                return result.into_bytes();
            }
            len = result.len();
        }
    }

    #[test]
    fn accepts_bounded_pax_path_override() {
        let mut tar = Vec::new();
        root(&mut tar);
        push(&mut tar, "Aquilum.app/Contents/Resources/", b'5', b"", "");
        let record = pax_record("path=Aquilum.app/Contents/Resources/pax.txt\n");
        push(&mut tar, "././@PaxHeader", b'x', &record, "");
        push(
            &mut tar,
            "Aquilum.app/Contents/Resources/placeholder",
            b'0',
            b"pax",
            "",
        );
        files(&mut tar);
        finish(&mut tar);
        let stage = Stage::new();
        unpack(Cursor::new(tar), &stage.0).unwrap();
        assert_eq!(
            fs::read(stage.0.join("Aquilum.app/Contents/Resources/pax.txt")).unwrap(),
            b"pax"
        );
    }

    #[test]
    fn rejects_pax_size_override() {
        let mut tar = Vec::new();
        root(&mut tar);
        let record = pax_record("size=999999999999\n");
        push(&mut tar, "././@PaxHeader", b'x', &record, "");
        push(&mut tar, "Aquilum.app/Contents/fake", b'0', b"no", "");
        files(&mut tar);
        finish(&mut tar);
        rejects(tar, "PAX size override is forbidden");
    }

    #[test]
    fn rejects_missing_critical_bundle_contents() {
        let mut tar = Vec::new();
        root(&mut tar);
        push(&mut tar, "Aquilum.app/Contents/Info.plist", b'0', b"x", "");
        finish(&mut tar);
        rejects(tar, "missing essential macOS bundle member");
    }

    #[test]
    fn rejects_invalid_symlink_as_essential_binary() {
        let mut tar = Vec::new();
        root(&mut tar);
        push(&mut tar, "Aquilum.app/Contents/Info.plist", b'0', b"x", "");
        push(
            &mut tar,
            "Aquilum.app/Contents/MacOS/aquilum-app",
            b'2',
            b"",
            "../Info.plist",
        );
        finish(&mut tar);
        rejects(tar, "not a regular file");
    }
