//! Explicit root-module coupling, not compiler name resolution.
use std::collections::{BTreeMap, BTreeSet};
use syn::{visit::{self, Visit}, UseTree};

type Names = BTreeSet<String>;
type Refs = BTreeMap<String, usize>;
type Edges = BTreeMap<String, BTreeMap<String, String>>;
mod delta;
pub(super) use delta::Delta;

fn name(id: &syn::Ident) -> String {
    id.to_string().trim_start_matches("r#").to_owned()
}

fn root_imports(tree: &UseTree, out: &mut Refs) {
    match tree {
        UseTree::Group(g) => {
            for t in &g.items { root_imports(t, out); }
        }
        UseTree::Path(p) if p.ident == "crate" => {
            fn children(t: &UseTree, out: &mut Refs) {
                match t {
                    UseTree::Group(g) => {
                        for t in &g.items { children(t, out); }
                    }
                    UseTree::Path(p) => add(&p.ident, out),
                    UseTree::Name(n) => add(&n.ident, out),
                    UseTree::Rename(r) => add(&r.ident, out),
                    UseTree::Glob(_) => {}
                }
            }
            children(&p.tree, out);
        }
        _ => {}
    }
}

fn add(id: &syn::Ident, out: &mut Refs) {
    let n = name(id);
    if n != "self" { out.entry(n).or_insert(id.span().start().line); }
}

#[derive(Default)]
struct References(Refs);

impl<'ast> Visit<'ast> for References {
    fn visit_path(&mut self, p: &'ast syn::Path) {
        let mut segments = p.segments.iter();
        if segments.next().is_some_and(|s| s.ident == "crate") {
            if let Some(s) = segments.next() { add(&s.ident, &mut self.0); }
        }
        visit::visit_path(self, p);
    }
    fn visit_item_use(&mut self, item: &'ast syn::ItemUse) {
        if !super::test_only(&item.attrs) { root_imports(&item.tree, &mut self.0); }
    }
    fn visit_item_mod(&mut self, item: &'ast syn::ItemMod) {
        if !super::test_only(&item.attrs) { visit::visit_item_mod(self, item); }
    }
    fn visit_item_fn(&mut self, item: &'ast syn::ItemFn) {
        if !super::test_only(&item.attrs) { visit::visit_item_fn(self, item); }
    }
    fn visit_item_impl(&mut self, item: &'ast syn::ItemImpl) {
        if !super::test_only(&item.attrs) { visit::visit_item_impl(self, item); }
    }
    fn visit_item_trait(&mut self, item: &'ast syn::ItemTrait) {
        if !super::test_only(&item.attrs) { visit::visit_item_trait(self, item); }
    }
    fn visit_impl_item_fn(&mut self, item: &'ast syn::ImplItemFn) {
        if !super::test_only(&item.attrs) { visit::visit_impl_item_fn(self, item); }
    }
    fn visit_trait_item_fn(&mut self, item: &'ast syn::TraitItemFn) {
        if !super::test_only(&item.attrs) { visit::visit_trait_item_fn(self, item); }
    }
}

#[derive(Default)]
struct RootFile {
    declarations: Vec<(String, Option<String>, bool)>,
    includes: Vec<String>,
    opaque_includes: usize,
}

fn literal_path(p: &str) -> bool {
    !p.is_empty() && p.split('/').all(|part|
        !part.is_empty() && part != "." && part != ".."
        && !part.contains('\\') && !part.contains(':'))
}

impl RootFile {
    fn from_ast(ast: &syn::File) -> Self {
        let mut file = Self::default();
        for item in &ast.items {
            match item {
                syn::Item::Mod(m) if !super::test_only(&m.attrs) => {
                    let path = m.attrs.iter().find(|a| a.path().is_ident("path"))
                        .map(|a| match &a.meta {
                            syn::Meta::NameValue(n) => match &n.value {
                                syn::Expr::Lit(syn::ExprLit { lit: syn::Lit::Str(s), .. }) => s.value(),
                                _ => String::new(),
                            },
                            _ => String::new(),
                        });
                    file.declarations.push((name(&m.ident), path, m.content.is_none()));
                }
                syn::Item::Macro(m) if m.mac.path.is_ident("include") && !super::test_only(&m.attrs) => {
                    match m.mac.parse_body::<syn::LitStr>() {
                        Ok(s) if literal_path(&s.value()) => file.includes.push(s.value()),
                        _ => file.opaque_includes += 1,
                    }
                }
                _ => {}
            }
        }
        file
    }
}

#[derive(Default)]
struct CrateGraph {
    roots: BTreeMap<String, RootFile>,
    refs: BTreeMap<String, Refs>,
}

#[derive(Default)]
struct RootIndex {
    names: Names,
    conventional: Names,
    aliases: BTreeMap<String, Names>,
    root_files: Names,
    gaps: Vec<String>,
}

impl RootIndex {
    fn discover(&mut self, file: &str, roots: &BTreeMap<String, RootFile>) {
        if !self.root_files.insert(file.to_owned()) { return; }
        let Some(root) = roots.get(file) else {
            self.gaps.push(format!("missing root include {file}"));
            return;
        };
        let parent = file.rsplit_once('/').map_or("", |(dir, _)| dir);
        let join = |p: &str| if parent.is_empty() { p.to_owned() } else { format!("{parent}/{p}") };
        for (n, path, external) in &root.declarations {
            self.names.insert(n.clone());
            if !external { continue; }
            match path {
                None if parent.is_empty() => { self.conventional.insert(n.clone()); }
                Some(p) if literal_path(p) => {
                    self.aliases.entry(join(p)).or_default().insert(n.clone());
                }
                _ => self.gaps.push(format!("unresolved module path {file}:{n}")),
            }
        }
        if root.opaque_includes > 0 {
            self.gaps.push(format!("{file}: {} nonliteral root includes", root.opaque_includes));
        }
        for inc in &root.includes { self.discover(&join(inc), roots); }
    }

    fn owner(&self, file: &str) -> Option<String> {
        if self.root_files.contains(file) { return None; }
        let mut candidates = self.aliases.get(file).cloned().unwrap_or_default();
        let top = file.split('/').next()?;
        let root = top.strip_suffix(".rs").unwrap_or(top);
        if self.conventional.contains(root) { candidates.insert(root.to_owned()); }
        if candidates.len() == 1 { candidates.into_iter().next() } else { None }
    }
}

#[derive(Default)]
pub(super) struct Inventory {
    core: CrateGraph,
    native: CrateGraph,
}

impl Inventory {
    pub(super) fn observe(&mut self, path: &str, ast: &syn::File) {
        let (g, relative) = if let Some(p) = path.strip_prefix("aquilum-app/core/src/") {
            (&mut self.core, p)
        } else if let Some(p) = path.strip_prefix("aquilum-app/native/src/") {
            (&mut self.native, p)
        } else { return };
        // Store root declarations for possible literal include fragments.
        g.roots.insert(relative.to_owned(), RootFile::from_ast(ast));
        let mut refs = References::default();
        refs.visit_file(ast);
        g.refs.insert(relative.to_owned(), refs.0);
    }

    pub(super) fn print(self) {
        println!("\n## Explicit root-module coupling (advisory inventory)");
        println!("Only parsed Core/Native sources; distinct known crate-qualified targets. \
            Excludes root wiring, own-module references, macro expansion, relative/aliased resolution \
            and unknown targets. Conditional branches are unioned, not a simultaneous build graph. \
            Cycles are coupling candidates, not Cargo dependency cycles or compiler errors.");
        self.core.print("aquilum-app/core/src", "lib.rs");
        self.native.print("aquilum-app/native/src", "main.rs");
    }
}

fn reachable(start: &str, edges: &Edges) -> Names {
    let mut seen = Names::new();
    let mut work = vec![start.to_owned()];
    while let Some(n) = work.pop() {
        if seen.insert(n.clone()) {
            if let Some(next) = edges.get(&n) { work.extend(next.keys().cloned()); }
        }
    }
    seen
}

fn components(edges: &Edges) -> Vec<Names> {
    let mut remaining: Names = edges.keys().cloned().collect();
    let mut groups = Vec::new();
    while let Some(first) = remaining.first().cloned() {
        let set: Names = reachable(&first, edges).into_iter()
            .filter(|n| reachable(n, edges).contains(&first)).collect();
        for n in &set { remaining.remove(n); }
        if set.len() > 1 { groups.push(set); }
    }
    groups.sort_by_key(|s| std::cmp::Reverse(s.len()));
    groups
}

fn internal_witnesses<'a>(group: &'a Names, edges: &'a Edges) -> Vec<(&'a str, &'a str, &'a str)> {
    group.iter().flat_map(|from| {
        edges[from].iter().filter_map(move |(to, witness)| {
            group.contains(to).then_some((from.as_str(), to.as_str(), witness.as_str()))
        })
    }).collect()
}

impl CrateGraph {
    fn print(self, prefix: &str, entry: &str) {
        let mut index = RootIndex::default();
        index.discover(entry, &self.roots);
        let mut edges: Edges = index.names.iter().map(|n| (n.clone(), BTreeMap::new())).collect();
        let mut mapped = 0;
        let mut wiring = 0;
        let mut unmapped = Vec::new();
        let mut unknown = 0;
        let mut file_risk = Vec::new();
        for (file, refs) in self.refs {
            if index.root_files.contains(&file) { wiring += 1; continue; }
            let Some(owner) = index.owner(&file) else { unmapped.push(file); continue };
            mapped += 1;
            let mut fanout = 0;
            for (target, line) in refs {
                if !index.names.contains(&target) { unknown += 1; continue; }
                if target == owner { continue; }
                fanout += 1;
                edges.entry(owner.clone()).or_default().entry(target)
                    .or_insert_with(|| format!("{file}:{line}"));
            }
            if fanout > 5 { file_risk.push((fanout, file)); }
        }
        let mut rows: Vec<_> = edges.iter().map(|(n, e)| (
            n, e.len(), edges.values().filter(|v| v.contains_key(n)).count()
        )).collect();
        rows.sort_by(|a, b| b.1.cmp(&a.1).then(b.2.cmp(&a.2)).then(a.0.cmp(b.0)));
        let edge_count: usize = rows.iter().map(|r| r.1).sum();
        let groups = components(&edges);
        println!("\n### {prefix}");
        println!("{} declared roots; {} distinct cross-root edges; {} cycle groups. \
            Files mapped: {}; root wiring excluded: {}; unmapped: {}; \
            unknown target/file pairs: {}; declaration gaps: {}.",
            rows.len(), edge_count, groups.len(), mapped, wiring, unmapped.len(), unknown, index.gaps.len());
        println!("\n| Root | Fan-out | Fan-in |");
        println!("| --- | ---: | ---: |");
        for (n, out, incoming) in &rows {
            println!("| {} | {} | {} |", super::clean(n), out, incoming);
        }
        file_risk.sort_by(|a, b| b.0.cmp(&a.0).then(a.1.cmp(&b.1)));
        let high = file_risk.iter().filter(|r| r.0 > 8).count();
        println!("\nFiles with >5 distinct other roots: {}; >8: {}.", file_risk.len(), high);
        for (count, file) in file_risk.iter().take(15) {
            println!("- {}: {} targets", super::clean(file), count);
        }
        for group in &groups {
            println!("\nCoupling group: {}", group.iter().map(|s| super::clean(s)).collect::<Vec<_>>().join(", "));
            let witnesses = internal_witnesses(group, &edges);
            println!("Internal edges: {}.", witnesses.len());
            for (from, to, witness) in witnesses {
                println!("- {} -> {}: {}", super::clean(from), super::clean(to), super::clean(witness));
            }
        }
        for gap in index.gaps.iter().take(15) { println!("- Declaration gap: {}", super::clean(gap)); }
        for file in unmapped.iter().take(15) { println!("- Unmapped: {}", super::clean(file)); }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn ast(s: &str) -> syn::File { syn::parse_file(s).unwrap() }

    #[test]
    fn qualified_paths_and_nested_use_groups_only() {
        let mut refs = References::default();
        refs.visit_file(&ast("use crate::{a::{X, Y}, b as other, self}; use {crate::c::Z, std::io}; use foreign::d; fn f(){ crate::a::run(); let _ = \"crate::fake::X\"; }"));
        assert_eq!(refs.0.keys().map(String::as_str).collect::<Vec<_>>(), ["a", "b", "c"]);
    }

    #[test]
    fn test_paths_are_excluded() {
        let mut refs = References::default();
        refs.visit_file(&ast("#[cfg(test)] use crate::a; #[cfg(test)] mod tests { use crate::b; } #[test] fn f(){crate::c::f();} fn g(){crate::d::g();}"));
        assert_eq!(refs.0.keys().map(String::as_str).collect::<Vec<_>>(), ["d"]);
    }

    #[test]
    fn includes_path_alias_and_ambiguous_source() {
        let roots = BTreeMap::from([
            ("main.rs".into(), RootFile::from_ast(&ast("mod ui; include!(\"mods.rs\"); #[cfg(test)] mod tests;"))),
            ("mods.rs".into(), RootFile::from_ast(&ast("#[path=\"helper/job.rs\"] mod job; mod core; mod inline {} #[path=\"ui/same.rs\"] mod extra;"))),
        ]);
        let mut index = RootIndex::default();
        index.discover("main.rs", &roots);
        assert!(index.gaps.is_empty());
        assert_eq!(index.owner("ui/leaf.rs").as_deref(), Some("ui"));
        assert_eq!(index.owner("helper/job.rs").as_deref(), Some("job"));
        assert_eq!(index.owner("core.rs").as_deref(), Some("core"));
        assert_eq!(index.owner("ui/same.rs"), None);
        assert_eq!(index.owner("mods.rs"), None);
        assert!(index.names.contains("inline"));
        assert!(!index.names.contains("tests"));
    }

    #[test]
    fn missing_and_dynamic_includes_report_gaps() {
        let roots = BTreeMap::from([("lib.rs".into(), RootFile::from_ast(&ast("include!(\"missing.rs\"); include!(concat!(\"a\", \".rs\"));")))]);
        let mut index = RootIndex::default();
        index.discover("lib.rs", &roots);
        assert_eq!(index.gaps.len(), 2);
    }

    #[test]
    fn internal_witnesses_are_complete_and_exclude_external_targets() {
        let group: Names = (0..6).map(|i| format!("n{i}")).collect();
        let external = "external".to_owned();
        let edges: Edges = group.iter().map(|from| {
            let targets = group.iter().filter(|to| *to != from)
                .chain(std::iter::once(&external))
                .map(|to| (to.clone(), format!("{from}/{to}"))).collect();
            (from.clone(), targets)
        }).collect();
        let witnesses = internal_witnesses(&group, &edges);
        assert_eq!(witnesses.len(), 30);
        assert_eq!(witnesses.first(), Some(&("n0", "n1", "n0/n1")));
        assert_eq!(witnesses.last(), Some(&("n5", "n4", "n5/n4")));
        assert!(witnesses.iter().all(|(_, to, _)| *to != "external"));
    }

    #[test]
    fn strong_components_separate_one_way_neighbors() {
        let edges = BTreeMap::from([
            ("a".into(), BTreeMap::from([("b".into(), "x".into())])),
            ("b".into(), BTreeMap::from([("a".into(), "x".into()), ("c".into(), "x".into())])),
            ("c".into(), BTreeMap::from([("d".into(), "x".into())])),
            ("d".into(), BTreeMap::from([("c".into(), "x".into())])),
            ("e".into(), BTreeMap::new()),
        ]);
        assert_eq!(components(&edges), vec![
            Names::from(["a".into(), "b".into()]),
            Names::from(["c".into(), "d".into()]),
        ]);
    }
}
