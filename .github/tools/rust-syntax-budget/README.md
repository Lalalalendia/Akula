# Rust syntax budget inventory

Run the existing lock-pinned parser from the repository root:

```sh
node .github/scripts/rust-syntax-budget.cjs --base=HEAD --head=HEAD --all
```

The inventory is a snapshot of all production paths selected by the existing
file ratchet, including test-only code in paths classified as production.
It reports physical function length, syntactic complexity, opaque macro
invocations and parse gaps. It is not a semantic CFG or a runtime benchmark.
Use the inventory candidate rows (including functions above either cap),
not the sum of the two metric counts, to track unique remaining functions.
Existing debt is not a new delta violation; comparison still blocks new or
worsening over-cap functions and delta parse gaps.

To compare a candidate with its base, pass their actual commit SHAs:

```sh
node .github/scripts/rust-syntax-budget.cjs --base=BASE_SHA --head=HEAD_SHA --all
```

Replace the placeholder SHAs with commits. This emits both the full inventory
and the ordinary changed-file delta when production paths changed. Changes
under this tool directory also request a complete inventory through the
existing CI policy. Neither mode changes the configured thresholds.

The same full-inventory invocation additionally reports every covered Rust
file above the existing production (600 lines) or test (1000 lines) cap.
It uses the file ratchet's existing path classification and physical line
metric against committed Git blobs, not the current working tree. Counts
above warning thresholds include files above the hard cap. Inventory
findings are observational and do not weaken or strengthen delta gates.

## Comparing coupling inventories during architectural refactors

Record the tested base and candidate commit SHAs together with both reports.
For each of Core and Native, compare the declared roots, distinct cross-root
edges, strongly connected groups, members and internal edges of each group,
and files with more than 5 or 8 distinct targets. Inspect the complete
internal-edge witnesses to distinguish eliminating an edge from merely
moving it to a new root. A smaller edge count alone does not demonstrate
that a cycle was broken; shared primitives may add one-way edges.

The graph is an advisory inventory of explicit crate-qualified references,
not Rust compiler name resolution. Conditional production branches are
unioned; test-only inline items are excluded from coupling. Relative paths,
aliases, macro expansion, root wiring and unmapped files limit coverage.
Record declaration gaps, unknown targets and unmapped counts separately;
do not infer absence of all semantic cycles from a zero advisory count.

For a staged series, run the full inventory on the final main-relative
candidate, alongside the normal delta gates, and compare with the last
accepted full inventory. Do not mix the counts of an unmerged candidate
with those of main. Preserve public compatibility exports and specialized
test routes; compare the exact tested tree before marking an item accepted.
