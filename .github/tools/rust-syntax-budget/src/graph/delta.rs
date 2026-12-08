//! Narrow file-level gate for explicit, known cross-root references only.
use super::{Names, References, RootFile, RootIndex, Visit, BTreeMap};
use crate::{clean, show};

const WARN: usize = 5;
const CAP: usize = 8;

fn scope(path: &str) -> Option<(&'static str, &'static str, &str)> {
    for (prefix, entry) in [
        ("aquilum-app/core/src", "lib.rs"),
        ("aquilum-app/native/src", "main.rs"),
    ] {
        if let Some(relative) = path.strip_prefix(prefix).and_then(|s| s.strip_prefix('/')) {
            return Some((prefix, entry, relative));
        }
    }
    None
}

// Only root wiring and literal root includes are needed for a delta scan.
fn load_index(reference: &str, prefix: &str, entry: &str) -> RootIndex {
    let mut roots = BTreeMap::new();
    let mut seen = Names::new();
    let mut pending = vec![entry.to_owned()];
    let mut gaps = Vec::new();
    while let Some(file) = pending.pop() {
        if !seen.insert(file.clone()) { continue; }
        let full = format!("{prefix}/{file}");
        let root = match show(reference, &full).and_then(|s| Ok(RootFile::from_ast(&syn::parse_file(&s)?))) {
            Ok(root) => root,
            Err(e) => {
                gaps.push(format!("{full}: {e}"));
                continue;
            }
        };
        let parent = file.rsplit_once('/').map_or("", |(dir, _)| dir);
        for inc in &root.includes {
            pending.push(if parent.is_empty() { inc.clone() } else { format!("{parent}/{inc}") });
        }
        roots.insert(file, root);
    }
    let mut index = RootIndex::default();
    index.discover(entry, &roots);
    index.gaps.extend(gaps);
    index
}

#[derive(Debug, PartialEq, Eq)]
enum Coverage {
    Known(Names),
    Wiring,
    Unmapped,
    Incomplete,
}

fn targets(index: &RootIndex, file: &str, ast: &syn::File) -> Coverage {
    if !index.gaps.is_empty() { return Coverage::Incomplete; }
    if index.root_files.contains(file) { return Coverage::Wiring; }
    let Some(owner) = index.owner(file) else { return Coverage::Unmapped };
    let mut references = References::default();
    references.visit_file(ast);
    Coverage::Known(references.0.into_keys().filter(|n|
        n != &owner && index.names.contains(n)).collect())
}

#[derive(Debug, PartialEq, Eq)]
struct Change {
    file: String,
    before: usize,
    after: usize,
    added: Names,
}

fn compare(file: &str, before: &Names, after: &Names) -> Option<Change> {
    (after.len() > WARN && after.len() > before.len()).then(|| Change {
        file: file.into(), before: before.len(), after: after.len(),
        added: after.difference(before).cloned().collect(),
    })
}

#[derive(Default)]
pub(crate) struct Delta {
    indexes: BTreeMap<(String, &'static str), RootIndex>,
    compared: usize,
    wiring: usize,
    skipped: Vec<String>,
    changes: Vec<Change>,
}

impl Delta {
    fn snapshot(&mut self, reference: &str, path: &str, ast: &syn::File) -> Option<Coverage> {
        let (prefix, entry, relative) = scope(path)?;
        let index = self.indexes.entry((reference.to_owned(), prefix))
            .or_insert_with(|| load_index(reference, prefix, entry));
        Some(targets(index, relative, ast))
    }

    pub(crate) fn observe(&mut self, base: &str, head: &str, old: &str, new: &str,
        old_ast: Option<&syn::File>, ast: &syn::File) {
        let Some(current) = self.snapshot(head, new, ast) else { return };
        let current = match current {
            Coverage::Known(s) => s,
            Coverage::Wiring => { self.wiring += 1; return; }
            reason => {
                self.skipped.push(format!("head {new}: {reason:?}"));
                return;
            }
        };
        // A file entering a different crate has no budget in that crate.
        let same_crate = scope(old).zip(scope(new)).is_some_and(|(a, b)| a.0 == b.0);
        let before = match (same_crate, old_ast) {
            (true, Some(ast)) => match self.snapshot(base, old, ast) {
                Some(Coverage::Known(s)) => s,
                Some(Coverage::Wiring) => Names::new(),
                reason => {
                    self.skipped.push(format!("base {old}: {reason:?}"));
                    return;
                }
            },
            _ => Names::new(),
        };
        self.compared += 1;
        if let Some(change) = compare(new, &before, &current) {
            self.changes.push(change);
        }
    }

    pub(crate) fn print(self) -> bool {
        let hard = self.changes.iter().filter(|c| c.after > CAP).count();
        println!("\n## Explicit file fan-out gate: {}", if hard == 0 { "PASS" } else { "HOLD" });
        println!("{} compared Core/Native files; {} root-wiring exclusions; {} unresolved comparisons; {} growth warnings; {} violations.",
            self.compared, self.wiring, self.skipped.len(), self.changes.len(), hard);
        for c in self.changes.iter().filter(|c| c.after > CAP)
            .chain(self.changes.iter().filter(|c| c.after <= CAP)).take(40) {
            println!("- {}: {} -> {} distinct other roots; added {}; {}",
                clean(&c.file), c.before, c.after,
                c.added.iter().map(|n| clean(n)).collect::<Vec<_>>().join(", "),
                if c.after > CAP { "HOLD" } else { "review" });
        }
        for s in self.skipped.iter().take(25) { println!("- Unresolved: {}", clean(s)); }
        println!("Counts only explicit crate-qualified known roots of unambiguously mapped changed files. \
            Root wiring, other crates, unknown names, aliases, macros and relative paths are not enforced. \
            Unresolved comparisons are reported, not classified as clean. Whole-module fan-in/out and coupling cycles remain advisory.");
        hard == 0
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn names(n: usize) -> Names { (0..n).map(|i| format!("m{i}")).collect() }
    fn ast(s: &str) -> syn::File { syn::parse_file(s).unwrap() }

    #[test]
    fn explicit_fanout_boundary_and_existing_debt() {
        assert!(compare("x", &names(0), &names(5)).is_none());
        assert_eq!(compare("x", &names(5), &names(6)).unwrap().after, 6);
        assert_eq!(compare("x", &names(8), &names(9)).unwrap().added, Names::from(["m8".into()]));
        assert!(compare("x", &names(14), &names(14)).is_none());
        assert!(compare("x", &names(14), &names(13)).is_none());
        assert_eq!(compare("x", &names(14), &names(15)).unwrap().after, 15);
    }

    #[test]
    fn only_known_other_roots_count_and_wiring_is_exempt() {
        let roots = BTreeMap::from([
            ("main.rs".into(), RootFile::from_ast(&ast("mod ui; mod host; mod app; include!(\"mods.rs\");"))),
            ("mods.rs".into(), RootFile::from_ast(&ast("#[path=\"special/job.rs\"] mod job;"))),
        ]);
        let mut index = RootIndex::default();
        index.discover("main.rs", &roots);
        let src = ast("use crate::{host::X, app::Y, ui::Z, job::J, unknown::Q}; use other::Z; fn f(){crate::host::run();}");
        assert_eq!(targets(&index, "ui/leaf.rs", &src), Coverage::Known(Names::from(["app".into(), "host".into(), "job".into()])));
        assert_eq!(targets(&index, "main.rs", &src), Coverage::Wiring);
        assert_eq!(targets(&index, "mods.rs", &src), Coverage::Wiring);
        assert_eq!(targets(&index, "bin/tool.rs", &src), Coverage::Unmapped);
        assert_eq!(targets(&index, "special/job.rs", &src), Coverage::Known(Names::from(["app".into(), "host".into(), "ui".into()])));
        index.gaps.push("missing".into());
        assert_eq!(targets(&index, "ui/leaf.rs", &src), Coverage::Incomplete);
    }

    #[test]
    fn crate_scope_is_not_inferred_from_arbitrary_paths() {
        assert!(scope("modules/a/src/lib.rs").is_none());
        assert!(scope("aquilum-app/core/src-other/file.rs").is_none());
        assert_eq!(scope("aquilum-app/native/src/ui/mod.rs"), Some(("aquilum-app/native/src", "main.rs", "ui/mod.rs")));
    }
}
