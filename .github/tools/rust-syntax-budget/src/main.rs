mod graph;
mod length_gate;

use quote::ToTokens;
use std::collections::{BTreeMap, VecDeque};
use std::error::Error;
use std::io::{self, Read};
use std::process::Command;
use syn::visit::{self, Visit};

const LINE_WARN: usize = 60;
const LINE_CAP: usize = 100;
const CC_WARN: usize = 10;
const CC_CAP: usize = 20;

#[derive(Debug, Clone, PartialEq, Eq)]
struct Metric {
    name: String,
    line: usize,
    lines: usize,
    complexity: usize,
    macros: usize,
}

#[derive(Default)]
struct Complexity {
    decisions: usize,
    macros: usize,
}

impl<'ast> Visit<'ast> for Complexity {
    // Named nested items are independent functions; closure and async-block
    // decisions are counted in their enclosing function.
    fn visit_item(&mut self, _: &'ast syn::Item) {}
    fn visit_expr_if(&mut self, n: &'ast syn::ExprIf) {
        self.decisions += 1;
        visit::visit_expr_if(self, n);
    }
    fn visit_expr_for_loop(&mut self, n: &'ast syn::ExprForLoop) {
        self.decisions += 1;
        visit::visit_expr_for_loop(self, n);
    }
    fn visit_expr_while(&mut self, n: &'ast syn::ExprWhile) {
        self.decisions += 1;
        visit::visit_expr_while(self, n);
    }
    fn visit_expr_loop(&mut self, n: &'ast syn::ExprLoop) {
        self.decisions += 1;
        visit::visit_expr_loop(self, n);
    }
    fn visit_expr_match(&mut self, n: &'ast syn::ExprMatch) {
        self.decisions += n.arms.len().saturating_sub(1);
        self.decisions += n.arms.iter().filter(|a| a.guard.is_some()).count();
        visit::visit_expr_match(self, n);
    }
    fn visit_expr_binary(&mut self, n: &'ast syn::ExprBinary) {
        if matches!(&n.op, syn::BinOp::And(_) | syn::BinOp::Or(_)) {
            self.decisions += 1;
        }
        visit::visit_expr_binary(self, n);
    }
    fn visit_expr_try(&mut self, n: &'ast syn::ExprTry) {
        self.decisions += 1;
        visit::visit_expr_try(self, n);
    }
    fn visit_macro(&mut self, _: &'ast syn::Macro) {
        self.macros += 1;
    }
}

fn test_only(attrs: &[syn::Attribute]) -> bool {
    attrs.iter().any(|a| {
        a.path().segments.last().is_some_and(|s| s.ident == "test")
            || (a.path().is_ident("cfg")
                && a.parse_args::<syn::Ident>().is_ok_and(|id| id == "test"))
    })
}

#[derive(Default)]
struct Collector {
    scope: Vec<String>,
    rows: Vec<Metric>,
}

impl Collector {
    fn record(&mut self, sig: &syn::Signature, block: &syn::Block) {
        let start = sig.fn_token.span.start().line;
        let end = block.brace_token.span.close().end().line;
        let mut cc = Complexity::default();
        cc.visit_block(block);
        let mut name = self.scope.clone();
        name.push(sig.ident.to_string());
        self.rows.push(Metric {
            name: name.join("::"),
            line: start,
            lines: end.saturating_sub(start) + 1,
            complexity: cc.decisions + 1,
            macros: cc.macros,
        });
    }

    fn push(&mut self, s: impl Into<String>) {
        self.scope.push(s.into());
    }
}

impl<'ast> Visit<'ast> for Collector {
    fn visit_item_mod(&mut self, n: &'ast syn::ItemMod) {
        if test_only(&n.attrs) {
            return;
        }
        self.push(n.ident.to_string());
        visit::visit_item_mod(self, n);
        self.scope.pop();
    }
    fn visit_item_impl(&mut self, n: &'ast syn::ItemImpl) {
        if test_only(&n.attrs) {
            return;
        }
        let ty = n.self_ty.to_token_stream().to_string();
        let name = match &n.trait_ {
            Some((_, p, _)) => format!("impl {} for {ty}", p.to_token_stream()),
            None => format!("impl {ty}"),
        };
        self.push(name);
        visit::visit_item_impl(self, n);
        self.scope.pop();
    }
    fn visit_item_trait(&mut self, n: &'ast syn::ItemTrait) {
        if test_only(&n.attrs) {
            return;
        }
        self.push(format!("trait {}", n.ident));
        visit::visit_item_trait(self, n);
        self.scope.pop();
    }
    fn visit_item_fn(&mut self, n: &'ast syn::ItemFn) {
        if test_only(&n.attrs) {
            return;
        }
        self.record(&n.sig, &n.block);
        self.push(n.sig.ident.to_string());
        visit::visit_item_fn(self, n);
        self.scope.pop();
    }
    fn visit_impl_item_fn(&mut self, n: &'ast syn::ImplItemFn) {
        if test_only(&n.attrs) {
            return;
        }
        self.record(&n.sig, &n.block);
        self.push(n.sig.ident.to_string());
        visit::visit_impl_item_fn(self, n);
        self.scope.pop();
    }
    fn visit_trait_item_fn(&mut self, n: &'ast syn::TraitItemFn) {
        if test_only(&n.attrs) {
            return;
        }
        if let Some(body) = &n.default {
            self.record(&n.sig, body);
            self.push(n.sig.ident.to_string());
            visit::visit_trait_item_fn(self, n);
            self.scope.pop();
        }
    }
}

fn collect_ast(ast: &syn::File) -> Vec<Metric> {
    let mut collector = Collector::default();
    collector.visit_file(ast);
    collector.rows
}

#[cfg(test)]
fn collect(src: &str) -> syn::Result<Vec<Metric>> {
    Ok(collect_ast(&syn::parse_file(src)?))
}

fn changed_risk(now: &Metric, before: Option<&Metric>) -> (bool, bool) {
    (
        now.lines > LINE_WARN && before.is_none_or(|b| now.lines > b.lines),
        now.complexity > CC_WARN && before.is_none_or(|b| now.complexity > b.complexity),
    )
}

fn show(reference: &str, path: &str) -> Result<String, Box<dyn Error>> {
    let output = Command::new("git").args(["show", &format!("{reference}:{path}")]).output()?;
    if !output.status.success() {
        return Err(format!("git show failed for {reference}:{path}").into());
    }
    Ok(String::from_utf8(output.stdout)?)
}

fn clean(s: &str) -> String {
    s.chars().map(|c| match c {
        '\n' | '\r' | '|' | '\u{60}' | '<' | '>' => ' ',
        _ => c,
    }).collect()
}

#[derive(Default)]
struct Report {
    parsed: usize,
    functions: usize,
    length_warn: usize,
    length_cap: usize,
    complexity_warn: usize,
    complexity_cap: usize,
    macros: usize,
    gaps: Vec<String>,
    candidates: Vec<Candidate>,
    length_regressions: Vec<length_gate::Violation>,
    complexity_regressions: Vec<length_gate::Violation>,
}

struct Candidate {
    file: String,
    metric: Metric,
    length: bool,
    complexity: bool,
    hard: bool,
}

fn displayed_candidates(candidates: &[Candidate], inventory: bool) -> Vec<&Candidate> {
    if inventory {
        // Never truncate the actionable over-cap backlog. Keep warning-only
        // examples bounded; delta reports retain the existing compact limit.
        candidates.iter().filter(|c| c.hard)
            .chain(candidates.iter().filter(|c| !c.hard).take(40))
            .collect()
    } else {
        candidates.iter().take(40).collect()
    }
}

fn inventory_area(file: &str) -> &str {
    for prefix in ["aquilum-app/core/src/", "aquilum-app/native/src/", "modules/"] {
        if let Some(rest) = file.strip_prefix(prefix) {
            let component = rest.split('/').next().unwrap_or(rest);
            return &file[..prefix.len() + component.len()];
        }
    }
    "other owned production"
}

fn print_inventory_backlog(candidates: &[Candidate]) {
    let mut groups: BTreeMap<&str, (usize, usize, usize)> = BTreeMap::new();
    for c in candidates.iter().filter(|c| c.hard) {
        let group = groups.entry(inventory_area(&c.file)).or_default();
        group.0 += 1;
        group.1 += usize::from(c.metric.lines > LINE_CAP);
        group.2 += usize::from(c.metric.complexity > CC_CAP);
    }
    println!("\n### Existing over-cap backlog by source area");
    println!("| Area | Unique functions | Length >100 | Complexity >20 |");
    println!("| --- | ---: | ---: | ---: |");
    for (area, (total, length, complexity)) in groups {
        println!("| {} | {} | {} | {} |", clean(area), total, length, complexity);
    }
    println!("All over-cap candidates follow, with up to 40 warning-only examples.");
}

impl Report {
    fn count(&mut self, metric: &Metric) {
        self.functions += 1;
        self.length_warn += usize::from(metric.lines > LINE_WARN);
        self.length_cap += usize::from(metric.lines > LINE_CAP);
        self.complexity_warn += usize::from(metric.complexity > CC_WARN);
        self.complexity_cap += usize::from(metric.complexity > CC_CAP);
        self.macros += metric.macros;
    }

    fn add(&mut self, file: &str, rows: Vec<Metric>, baseline: Option<Vec<Metric>>) {
        if let Some(before) = &baseline {
            self.length_regressions.extend(length_gate::regressions(file, &rows, before));
            self.complexity_regressions.extend(length_gate::complexity_regressions(file, &rows, before));
        }
        // None means the baseline could not be parsed, not that every
        // function is new. Count head metrics but do not claim a delta.
        let mut previous: Option<BTreeMap<String, VecDeque<Metric>>> =
            baseline.map(|rows| {
                let mut map: BTreeMap<String, VecDeque<Metric>> = BTreeMap::new();
                for m in rows {
                    map.entry(m.name.clone()).or_default().push_back(m);
                }
                map
            });
        self.parsed += 1;
        for metric in rows {
            self.count(&metric);
            let Some(map) = &mut previous else { continue };
            let old = map.get_mut(&metric.name).and_then(VecDeque::pop_front);
            let (length, complexity) = changed_risk(&metric, old.as_ref());
            if length || complexity {
                let hard = (length && metric.lines > LINE_CAP)
                    || (complexity && metric.complexity > CC_CAP);
                self.candidates.push(Candidate {
                    file: file.to_owned(), metric, length, complexity, hard,
                });
            }
        }
    }

    fn blocked(&self, inventory: bool) -> bool {
        !inventory && (!self.length_regressions.is_empty() || !self.complexity_regressions.is_empty() || !self.gaps.is_empty())
    }

    fn print(mut self, files: usize, inventory: bool) -> bool {
        let blocked = self.blocked(inventory);
        println!("## Rust function syntax budget (length and syntactic complexity ratchets)");
        println!("\nMode: {}.", if inventory { "full production inventory" } else { "changed production files" });
        println!("Parsed head files: {}/{}; functions: {}; opaque macro invocations: {}.",
            self.parsed, files, self.functions, self.macros);
        println!("\n| Metric | Above review threshold | Above candidate cap |");
        println!("| --- | ---: | ---: |");
        println!("| Function lines (60 / 100) | {} | {} |", self.length_warn, self.length_cap);
        println!("| Syntactic cyclomatic complexity (10 / 20) | {} | {} |", self.complexity_warn, self.complexity_cap);
        let hard = self.candidates.iter().filter(|c| c.hard).count();
        println!("\n{} review candidates, including {} above a candidate cap; {} parse gaps.",
            self.candidates.len(), hard, self.gaps.len());
        self.candidates.sort_by_key(|c| std::cmp::Reverse((
            c.hard, c.metric.lines.max(c.metric.complexity.saturating_mul(5)))));
        if inventory {
            print_inventory_backlog(&self.candidates);
        }
        if !self.candidates.is_empty() {
            println!("\n| Source | Function | Lines | Complexity | Reason |");
            println!("| --- | --- | ---: | ---: | --- |");
            for c in displayed_candidates(&self.candidates, inventory) {
                let reason = match (c.length, c.complexity) {
                    (true, true) => "length + complexity",
                    (true, false) => "length",
                    _ => "complexity",
                };
                println!("| {}:{} | {} | {} | {} | {}{} |", clean(&c.file),
                    c.metric.line, clean(&c.metric.name), c.metric.lines,
                    c.metric.complexity, reason, if c.hard { " (cap)" } else { "" });
            }
        }
        if !self.gaps.is_empty() {
            println!("\n### Parse gaps (not counted as clean)");
            for gap in self.gaps.iter().take(25) {
                println!("- {}", clean(gap));
            }
        }
        if inventory {
            println!("\nInventory is observational: existing function debt does not block this scan.");
        } else {
            for (name, unit, cap, violations) in [
                ("length", "lines", LINE_CAP, &self.length_regressions),
                ("complexity", "syntactic complexity", CC_CAP, &self.complexity_regressions),
            ] {
                let hold = !violations.is_empty() || !self.gaps.is_empty();
                println!("\n### Function {name} gate: {}", if hold { "HOLD" } else { "PASS" });
                println!("{} new or worsening functions above {cap} {unit}; {} comparison gaps.",
                    violations.len(), self.gaps.len());
                for v in violations.iter().take(40) {
                    let before = v.before.map_or_else(|| "new".into(), |n| n.to_string());
                    println!("- {}:{} | {} | {} -> {} {unit}", clean(&v.file), v.line, clean(&v.name), before, v.after);
                }
                if violations.len() > 40 {
                    println!("- {} additional violations", violations.len() - 40);
                }
            }
        }
        println!("\nUnexpanded macros and conditional compilation are not a semantic CFG. \
            The metric counts one plus if/loop branches, match alternatives/guards, \
            short-circuit boolean operators and question-mark exits. \
            Length is physical lines from the fn token to the closing brace. \
            New or worsening over-cap function length or syntactic complexity and delta parse gaps block. Root-level coupling groups remain advisory.");
        !blocked
    }
}

fn main() -> Result<(), Box<dyn Error>> {
    let args: Vec<_> = std::env::args().skip(1).collect();
    if args.len() != 3 || !matches!(args[2].as_str(), "inventory" | "delta") {
        return Err("Usage: akula-rust-syntax-budget BASE HEAD inventory|delta (NUL-separated old/new path pairs on stdin)".into());
    }
    let inventory = args[2] == "inventory";
    let mut input = String::new();
    io::stdin().read_to_string(&mut input)?;
    let paths: Vec<_> = input.split_terminator('\0').collect();
    if paths.len() % 2 != 0 {
        return Err("Invalid path pairs".into());
    }
    let mut report = Report::default();
    let mut graph = inventory.then(graph::Inventory::default);
    let mut delta = (!inventory).then(graph::Delta::default);
    for pair in paths.chunks_exact(2) {
        let (old, new) = (pair[0], pair[1]);
        let current = show(&args[1], new)?;
        let ast = match syn::parse_file(&current) {
            Ok(ast) => ast,
            Err(e) => {
                report.gaps.push(format!("head {new}: {e}"));
                continue;
            }
        };
        if let Some(graph) = &mut graph { graph.observe(new, &ast); }
        let rows = collect_ast(&ast);
        let baseline_ast = if inventory || old.is_empty() {
            None
        } else {
            match syn::parse_file(&show(&args[0], old)?) {
                Ok(ast) => Some(ast),
                Err(e) => {
                    report.gaps.push(format!("base {old}: {e}"));
                    None
                }
            }
        };
        let baseline = if inventory || old.is_empty() {
            Some(Vec::new())
        } else {
            baseline_ast.as_ref().map(collect_ast)
        };
        if let Some(delta) = &mut delta {
            if baseline.is_some() {
                delta.observe(&args[0], &args[1], old, new, baseline_ast.as_ref(), &ast);
            }
        }
        report.add(new, rows, baseline);
    }
    let passed = report.print(paths.len() / 2, inventory);
    if let Some(graph) = graph { graph.print(); }
    let coupling_passed = delta.is_none_or(graph::Delta::print);
    if !passed || !coupling_passed {
        return Err("Rust syntax ratchet failed (see report above)".into());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn actual_syntax_not_text_in_comments_or_strings() {
        let src = "fn f() {\n// if while && ?\nlet _ = \"if && ?\";\n}";
        let rows = collect(src).unwrap();
        assert_eq!(rows.len(), 1);
        assert_eq!((rows[0].line, rows[0].lines, rows[0].complexity), (1, 4, 1));
    }

    #[test]
    fn branch_definition_includes_guards_boolean_and_question_mark() {
        let rows = collect("fn f(){ if a && b { for _ in xs { work()?; } } else { match x { 0 if a => foo!(), _ => () } } }").unwrap();
        assert_eq!((rows[0].complexity, rows[0].macros), (7, 1));
    }

    #[test]
    fn nested_functions_have_separate_complexity() {
        let rows = collect("fn outer(){ fn inner(){ if a {} } let _ = || if b {}; }").unwrap();
        assert_eq!((rows[0].name.as_str(), rows[0].complexity), ("outer", 2));
        assert_eq!((rows[1].name.as_str(), rows[1].complexity), ("outer::inner", 2));
    }

    #[test]
    fn distinguish_impl_trait_module_and_default_methods() {
        let rows = collect("mod m { struct A; impl A { fn run(&self) {} } trait T { fn absent(); fn run() {} } impl T for A { fn run() {} } }").unwrap();
        let names: Vec<_> = rows.iter().map(|r| r.name.as_str()).collect();
        assert_eq!(names, ["m::impl A::run", "m::trait T::run", "m::impl T for A::run"]);
    }

    #[test]
    fn test_only_items_are_not_production_functions() {
        let rows = collect("#[cfg(test)] mod tests { fn helper(){} } #[test] fn unit() {} #[tokio::test] async fn async_unit() {} fn real(){}").unwrap();
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].name, "real");
    }

    fn metric(lines: usize, complexity: usize) -> Metric {
        Metric { name: "f".into(), line: 1, lines, complexity, macros: 0 }
    }

    #[test]
    fn exact_boundaries_and_no_growth() {
        assert_eq!(changed_risk(&metric(60, 10), None), (false, false));
        assert_eq!(changed_risk(&metric(61, 11), None), (true, true));
        assert_eq!(changed_risk(&metric(120, 25), Some(&metric(120, 25))), (false, false));
        assert_eq!(changed_risk(&metric(119, 26), Some(&metric(120, 25))), (false, true));
        let mut report = Report::default();
        report.add("f.rs", vec![metric(100, 20)], Some(Vec::new()));
        assert!(!report.candidates[0].hard);
        report.add("g.rs", vec![metric(101, 21)], Some(Vec::new()));
        assert!(report.candidates[1].hard);
    }

    #[test]
    fn invalid_source_and_unavailable_baseline_are_explicit() {
        assert!(collect("fn broken(").is_err());
        let mut report = Report::default();
        report.add("f.rs", vec![metric(150, 40)], None);
        assert_eq!(report.length_cap, 1);
        assert!(report.candidates.is_empty());
        assert!(!report.blocked(false));
        report.gaps.push("missing baseline".into());
        assert!(report.blocked(false));
        assert!(!report.blocked(true));
    }

    #[test]
    fn length_and_complexity_block_delta_but_not_inventory() {
        let mut report = Report::default();
        report.add("f.rs", vec![metric(100, 20)], Some(Vec::new()));
        assert!(!report.blocked(false));
        report.add("g.rs", vec![metric(100, 21)], Some(Vec::new()));
        assert!(report.blocked(false));
        assert!(report.length_regressions.is_empty());
        assert!(!report.blocked(true));
        let mut report = Report::default();
        report.add("h.rs", vec![metric(101, 1)], Some(Vec::new()));
        assert!(report.blocked(false));
        assert!(report.complexity_regressions.is_empty());
    }

    #[test]
    fn inventory_lists_all_over_cap_functions_without_expanding_delta_output() {
        let mut report = Report::default();
        for n in 0..55 {
            report.add(&format!("aquilum-app/native/src/ui/f{n}.rs"), vec![metric(101, 21)], Some(Vec::new()));
        }
        for n in 0..45 {
            report.add(&format!("aquilum-app/core/src/search/f{n}.rs"), vec![metric(61, 11)], Some(Vec::new()));
        }
        let all = displayed_candidates(&report.candidates, true);
        assert_eq!(all.iter().filter(|c| c.hard).count(), 55);
        assert_eq!(all.iter().filter(|c| !c.hard).count(), 40);
        assert_eq!(displayed_candidates(&report.candidates, false).len(), 40);
        assert_eq!(inventory_area("aquilum-app/native/src/ui/a.rs"), "aquilum-app/native/src/ui");
        assert_eq!(inventory_area("modules/text-delta-codec/src/codec.rs"), "modules/text-delta-codec");
    }
}
