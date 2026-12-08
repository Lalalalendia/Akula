use std::{fs, io::Write, path::PathBuf, process::{Command, Output, Stdio}, time::{SystemTime, UNIX_EPOCH}};

struct Repo(PathBuf);
impl Repo {
    fn new() -> Self {
        let suffix = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos();
        let root = std::env::temp_dir().join(format!("akula-length-{}-{suffix}", std::process::id()));
        fs::create_dir(&root).unwrap();
        let repo = Self(root);
        repo.git(&["init", "-q"]);
        repo.git(&["config", "user.name", "CI"]);
        repo.git(&["config", "user.email", "ci@example.invalid"]);
        repo
    }
    fn git(&self, args: &[&str]) -> String {
        let output = Command::new("git").args(args).current_dir(&self.0).output().unwrap();
        assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
        String::from_utf8(output.stdout).unwrap().trim().to_owned()
    }
    fn commit(&self, source: &str) -> String {
        fs::write(self.0.join("file.rs"), source).unwrap();
        self.git(&["add", "file.rs"]);
        self.git(&["commit", "-qm", "fixture"]);
        self.git(&["rev-parse", "HEAD"])
    }
    fn scan(&self, base: &str, head: &str, mode: &str, old: &str) -> Output {
        let mut child = Command::new(env!("CARGO_BIN_EXE_akula-rust-syntax-budget"))
            .args([base, head, mode]).current_dir(&self.0)
            .stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped())
            .spawn().unwrap();
        child.stdin.take().unwrap().write_all(format!("{old}\0file.rs\0").as_bytes()).unwrap();
        child.wait_with_output().unwrap()
    }
}
impl Drop for Repo {
    fn drop(&mut self) { let _ = fs::remove_dir_all(&self.0); }
}

fn body(lines: usize) -> String {
    format!("fn f() {{\n{}}}\n", "    let _ = 1;\n".repeat(lines - 2))
}

#[test]
fn cli_fails_new_over_cap_and_allows_unchanged_or_shrinking_debt() {
    let repo = Repo::new();
    let base = repo.commit(&body(100));
    let large = repo.commit(&body(101));
    let out = repo.scan(&base, &large, "delta", "file.rs");
    assert!(!out.status.success());
    assert!(String::from_utf8_lossy(&out.stdout).contains("Function length gate: HOLD"));
    assert!(repo.scan(&base, &large, "inventory", "").status.success());
    let shrunk = repo.commit(&body(100));
    assert!(repo.scan(&large, &shrunk, "delta", "file.rs").status.success());
    let same_debt = repo.commit(&body(101));
    let changed = repo.commit(&body(101).replace("let _ = 1;", "let _ = 2;"));
    assert!(repo.scan(&same_debt, &changed, "delta", "file.rs").status.success());
}

#[test]
fn cli_does_not_count_parse_failure_as_a_passing_delta() {
    let repo = Repo::new();
    let base = repo.commit(&body(10));
    let bad = repo.commit("fn broken(");
    let out = repo.scan(&base, &bad, "delta", "file.rs");
    assert!(!out.status.success());
    assert!(String::from_utf8_lossy(&out.stdout).contains("Parse gaps"));
    assert!(repo.scan(&base, &bad, "inventory", "").status.success());
    let good = repo.commit(&body(10));
    assert!(!repo.scan(&bad, &good, "delta", "file.rs").status.success());
}
