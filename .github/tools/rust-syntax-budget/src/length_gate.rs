//! Shared per-function syntax-metric ratchet.
use std::collections::BTreeMap;
use super::{Metric, LINE_CAP, CC_CAP};

#[derive(Debug, PartialEq, Eq)]
pub(super) struct Violation {
    pub(super) file: String,
    pub(super) name: String,
    pub(super) line: usize,
    pub(super) before: Option<usize>,
    pub(super) after: usize,
}

// A lexical function identity can have several cfg variants. Compare their
// descending metric multisets, not declaration order, to avoid blocking
// reorder-only edits. This is a conservative budget pool for duplicates.
pub(super) fn regressions(file: &str, head: &[Metric], base: &[Metric]) -> Vec<Violation> {
    regressions_by(file, head, base, LINE_CAP, |r| r.lines)
}

pub(super) fn complexity_regressions(file: &str, head: &[Metric], base: &[Metric]) -> Vec<Violation> {
    regressions_by(file, head, base, CC_CAP, |r| r.complexity)
}

fn regressions_by(file: &str, head: &[Metric], base: &[Metric], cap: usize,
    value: fn(&Metric) -> usize) -> Vec<Violation> {
    fn group(rows: &[Metric], value: fn(&Metric) -> usize) -> BTreeMap<&str, Vec<&Metric>> {
        let mut map: BTreeMap<&str, Vec<&Metric>> = BTreeMap::new();
        for row in rows {
            map.entry(&row.name).or_default().push(row);
        }
        for group in map.values_mut() {
            group.sort_by_key(|r| (std::cmp::Reverse(value(r)), r.line));
        }
        map
    }

    let previous = group(base, value);
    let mut violations = Vec::new();
    for (name, rows) in group(head, value) {
        let old = previous.get(name);
        for (i, row) in rows.iter().enumerate() {
            let before = old.and_then(|g| g.get(i)).map(|r| value(r));
            let after = value(row);
            if after > cap && before.is_none_or(|n| after > n) {
                violations.push(Violation {
                    file: file.into(), name: name.into(), line: row.line,
                    before, after,
                });
            }
        }
    }
    violations.sort_by_key(|v| (v.line, v.name.clone()));
    violations
}

#[cfg(test)]
mod tests {
    use super::*;
    fn m(name: &str, lines: usize, line: usize) -> Metric {
        Metric { name: name.into(), line, lines, complexity: 1, macros: 0 }
    }
    fn count(head: &[Metric], base: &[Metric]) -> usize {
        regressions("source.rs", head, base).len()
    }

    #[test]
    fn exact_cap_for_new_and_existing_functions() {
        assert_eq!(count(&[m("a", 100, 1)], &[]), 0);
        assert_eq!(count(&[m("a", 101, 1)], &[]), 1);
        assert_eq!(count(&[m("a", 100, 1)], &[m("a", 60, 1)]), 0);
        assert_eq!(count(&[m("a", 101, 1)], &[m("a", 100, 1)]), 1);
    }

    #[test]
    fn debt_may_shrink_or_remain_but_not_grow() {
        let base = [m("a", 150, 1)];
        assert_eq!(count(&[m("a", 150, 30)], &base), 0);
        assert_eq!(count(&[m("a", 149, 1)], &base), 0);
        assert_eq!(count(&[m("a", 151, 1)], &base), 1);
        assert_eq!(count(&[m("a", 100, 1)], &base), 0);
        assert_eq!(count(&[], &base), 0);
    }

    #[test]
    fn cfg_variants_can_reorder_but_not_expand_the_debt_pool() {
        let base = [m("f", 150, 1), m("f", 110, 200)];
        assert_eq!(count(&[m("f", 110, 1), m("f", 150, 200)], &base), 0);
        assert_eq!(count(&[m("f", 149, 1), m("f", 111, 200)], &base), 1);
        assert_eq!(count(&[m("f", 150, 1), m("f", 110, 200), m("f", 101, 400)], &base), 1);
    }

    #[test]
    fn independent_lexical_names_cannot_share_debt() {
        let found = regressions("source.rs", &[m("b::f", 101, 20)], &[m("a::f", 150, 1)]);
        assert_eq!(found, [Violation {
            file:"source.rs".into(), name:"b::f".into(), line:20, before:None, after:101,
        }]);
    }

    fn cc(name: &str, complexity: usize, line: usize) -> Metric {
        Metric { name: name.into(), line, lines: 5, complexity, macros: 0 }
    }

    #[test]
    fn complexity_uses_its_own_cap_and_debt_pool() {
        let count = |head: &[Metric], base: &[Metric]| complexity_regressions("x.rs", head, base).len();
        assert_eq!(count(&[cc("a", 20, 1)], &[]), 0);
        assert_eq!(count(&[cc("a", 21, 1)], &[]), 1);
        assert_eq!(count(&[cc("a", 21, 1)], &[cc("a", 20, 1)]), 1);
        assert_eq!(count(&[cc("a", 40, 1)], &[cc("a", 40, 1)]), 0);
        assert_eq!(count(&[cc("a", 39, 1)], &[cc("a", 40, 1)]), 0);
        assert_eq!(count(&[cc("a", 41, 1)], &[cc("a", 40, 1)]), 1);
        assert_eq!(regressions("x.rs", &[cc("a", 99, 1)], &[]).len(), 0);
    }

    #[test]
    fn cfg_variants_reorder_without_spurious_complexity_growth() {
        let base = [cc("a", 33, 1), cc("a", 22, 100)];
        assert!(complexity_regressions("x.rs", &[cc("a", 22, 1), cc("a", 33, 100)], &base).is_empty());
        assert_eq!(complexity_regressions("x.rs", &[cc("a", 23, 1), cc("a", 33, 100)], &base).len(), 1);
    }
}
