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
        self.commit_path("file.rs", source)
    }
    fn commit_path(&self, path: &str, source: &str) -> String {
        let file = self.0.join(path);
        fs::create_dir_all(file.parent().unwrap()).unwrap();
        fs::write(file, source).unwrap();
        self.git(&["add", path]);
        self.git(&["commit", "-qm", "fixture"]);
        self.git(&["rev-parse", "HEAD"])
    }
    fn scan(&self, base: &str, head: &str, mode: &str, old: &str) -> Output {
        self.scan_path(base, head, mode, old, "file.rs")
    }
    fn scan_path(&self, base: &str, head: &str, mode: &str, old: &str, new: &str) -> Output {
        let mut child = Command::new(env!("CARGO_BIN_EXE_akula-rust-syntax-budget"))
            .args([base, head, mode]).current_dir(&self.0)
            .stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped())
            .spawn().unwrap();
        child.stdin.take().unwrap().write_all(format!("{old}\0{new}\0").as_bytes()).unwrap();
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

fn decisions(n: usize) -> String {
    format!("fn f() {{ {} }}\n", "if true {} ".repeat(n - 1))
}

#[test]
fn cli_complexity_enforces_growth_independently_of_length() {
    let repo = Repo::new();
    let base = repo.commit(&decisions(20));
    let large = repo.commit(&decisions(21));
    let out = repo.scan(&base, &large, "delta", "file.rs");
    assert!(!out.status.success());
    let report = String::from_utf8_lossy(&out.stdout);
    assert!(report.contains("Function length gate: PASS"));
    assert!(report.contains("Function complexity gate: HOLD"));
    assert!(repo.scan(&base, &large, "inventory", "").status.success());
    let small = repo.commit(&decisions(19));
    assert!(repo.scan(&large, &small, "delta", "file.rs").status.success());
}

fn references(n: usize) -> String {
    (0..n).map(|i| format!("use crate::m{i}::X;\n")).collect()
}

#[test]
fn cli_explicit_fanout_blocks_growth_but_not_old_debt_or_root_wiring() {
    let repo = Repo::new();
    let root = "aquilum-app/core/src/lib.rs";
    let leaf = "aquilum-app/core/src/app.rs";
    let declarations: String = std::iter::once("mod app;\n".to_owned())
        .chain((0..15).map(|i| format!("mod m{i};\n"))).collect();
    repo.commit_path(root, &declarations);
    let base = repo.commit_path(leaf, &references(8));
    let large = repo.commit_path(leaf, &references(9));
    let out = repo.scan_path(&base, &large, "delta", leaf, leaf);
    assert!(!out.status.success());
    assert!(String::from_utf8_lossy(&out.stdout).contains("Explicit file fan-out gate: HOLD"));
    let same = repo.commit_path(leaf, &(references(9) + "// unchanged debt\n"));
    assert!(repo.scan_path(&large, &same, "delta", leaf, leaf).status.success());
    let wiring = repo.commit_path(root, &(declarations + &references(12)));
    let out = repo.scan_path(&same, &wiring, "delta", root, root);
    assert!(out.status.success());
    assert!(String::from_utf8_lossy(&out.stdout).contains("1 root-wiring exclusions"));
}
