# Akula architecture and CI budgets

Status: **file size, function length, syntactic complexity, explicit file fan-out and workflow fan-out ratchets enforced; aggregate coupling and runtime metrics advisory** (9 December 2026). All checks reuse existing CI lanes; no new required status check.

## Verified initial observations

The initial audit inspected 19 GitHub Actions workflow files and the available first 390 workflow runs (repository history from 16-17 October 2026). Successful Application checks had median ~7.0 min and p90 ~8.8 min (90 samples). There were 130 PR branch/SHA pairs with median three and maximum five workflows. These numbers are a short, nonrepresentative baseline, **not** a validated production SLO.

The Git tree had 892 own Rust files under core/native (non-vendor) plus 315 vendored Rust files. Vendored dependencies, generated files, test files, fixtures and intentionally isolated performance harnesses must not count toward production module-size drift warnings.

## Fast PR gate: enforced file size and workflow fan-out

The existing `ci-file-ratchet.cjs` check in Application checks compares the PR base with the tested HEAD. Limits count physical lines in owned Rust files, not bytes or functions.

| Rust source class | Review warning on growth/new file | Hard cap |
| --- | ---: | ---: |
| Production | >400 | >600 |
| Test | >800 | >1000 |

Files within the cap may grow up to it. An existing over-cap file may remain the same size or shrink, but may not grow while above its cap; a new file must meet the cap. Git-detected renames preserve the debt baseline for the same source class, and moves between test and production use the destination limit as for a new file. Coverage includes Rust source and tests in `aquilum-app/<crate>/{src,tests,test}` and `modules/**/{src,tests,test}`, including named test files and test directories; excludes vendor, generated, fixtures and probes. Inline test blocks count with their containing file.

Workflow fan-out protections retain the previous scope and behavior: no new global PR workflow, no increased existing source subscription count, no silent replacement workflow consumer except the separately verified native-language consolidation, no increased rename fan-out, and at most six path-filtered PR workflow subscriptions for a new owned production source. Existing global workflows and the required Main PR gate remain intact.

No extra workflow or runner is introduced.

## Fast PR gate: architecture delta

`.github/scripts/architecture-budget.cjs` is run from the existing `Main PR gate`. It compares Git objects at the PR base and merge HEAD, and reports changed own-production Rust modules: source lines, reference breadth to root `crate::` modules, public re-exports, new child modules and new direct dependencies in core/native Cargo.toml. The output appears in the GitHub Actions step summary.

Initial review thresholds (all **non-blocking**):

- Increasing distinct root-module references beyond 5; beyond 8 is a priority review warning, not a merge block. A real dependency analysis must precede hard architectural fan-out enforcement.
- At least 3 new re-exports beyond 12, or at least 3 child modules beyond 20.
- Net PR growth over 500 production Rust lines, more than 10 new production modules, or more than 2 added direct dependencies.

Metrics are intentionally heuristic. Parsing Rust source with regular expressions is **not** a real compiler dependency graph, and it does not measure inbound fan-in, runtime call fan-out, cyclic dependencies, or compilation impact. Treat warnings as prompts to review; large necessary changes are permissible.

Tests for this logic run on every PR in the stable `Main PR gate`. A malfunction in the check implementation can fail CI, but exceeding these advisory architecture budgets cannot. File-size and workflow fan-out violations are enforced by the separate ratchet above.

## Rust function syntax audit (CI-ARCH-02 / CI-ARCH-04 length ratchet)

The isolated lock-pinned `syn` parser in `.github/tools/rust-syntax-budget` uses four crate versions already present in the application lockfile. It is not linked into Akula and does not change application dependencies. The existing architecture-budget CI summary invokes `rust-syntax-budget.cjs`; unrelated changes skip the Rust parser, ordinary production changes compare only changed Git objects, and parser-tool changes run the parser unit tests and a full owned production inventory. Run a manual inventory with `node .github/scripts/rust-syntax-budget.cjs --base=HEAD --head=HEAD --all`. No new workflow or runner.

Function length counts physical lines from the `fn` token through the closing brace. Syntactic cyclomatic complexity counts one plus if/for/while/loop decisions, match alternatives and guards, short-circuit boolean operators, and question-mark exits. Named nested functions are independent; closure and async-block decisions count in their enclosing function. Free functions, inherent/trait implementations and trait default bodies are inspected. Separate test files, exact cfg(test) items and test-attributed functions are excluded. Inline macros are opaque and reported; conditional branches are not evaluated. This is a source syntax metric, not an expanded compiler CFG.

| Metric | Review | Hard limit for new/worsening debt |
| --- | ---: | ---: |
| Function length | >60 | >100 |
| Syntactic complexity | >10 | >20 |

Function length is enforced in delta mode: new functions must be <=100 lines; an existing function above 100 may remain the same size or shrink but cannot grow while above the cap. Lexical scope/function name is the identity within a file; Git-detected file renames preserve the base. Duplicate lexical identities (e.g. cfg variants) compare descending length multisets so reordering alone does not block. This is a conservative shared pool; moving a function to another file or changing its lexical identity is treated as new. Syntactic complexity is enforced with the same independent no-growth rule at 20, using its own descending complexity multiset for duplicate identities. This is a declared syntax budget, not an expanded compiler CFG; opaque macros are not a measured reduction in real control flow. A changed head or base parse gap blocks delta validation; inventory is observational. Tool+production changes run both inventory and delta, so inventory cannot bypass the ratchet. The report is published before propagating a failed analyzer status. No waiver or runtime behavior change is introduced.

## Explicit root-module coupling (CI-ARCH-03 calibration)

The complete inventory also reports a Core/Native root-module graph from the parsed syntax. Root declarations are taken from the crate entry points and literal top-level include fragments; conventional source paths and exact literal path attributes map source files to owners. Ambiguous/unmapped files, missing includes, unknown targets and excluded root wiring are counted. The graph counts distinct cross-root references from crate-qualified paths and grouped crate-qualified imports, deduplicates edges, reports incoming/outgoing counts, finds strongly connected groups and records a source witness for edges inside them. File-level review thresholds are >5 and >8 distinct other root modules. CI-ARCH-05 enforces new or increasing explicit file fan-out above 8 only for unambiguously mapped changed Core/Native files, with no-growth grandfathering. Root entry and literal root include wiring are exempt; aggregate module fan-in/out and coupling groups remain advisory.

This is not a compiler-resolved dependency or call graph: aliases, relative paths, macro expansion, inline root wiring, custom nested module layout and conditional compilation are not completely resolved. Feature/OS branches are unioned. A strongly connected group indicates explicit source coupling, not an illegal Cargo cycle. Ordinary changed-file PRs load only root declaration context and changed files at base/head; unknown targets are excluded, ambiguous or incomplete ownership is reported as unresolved and does not block. Other crates and references through aliases, macros or relative paths are not covered by this gate. A move across crates has no inherited fan-out allowance; detected file renames within a crate retain the baseline. Unchanged files are not rescanned on declaration changes, so this is not a full graph regression proof. Ordinary changed-file PRs do not trigger a complete graph scan. Full inventory runs when the analyzer changes or with the existing manual --all command. Inventory includes a source-area breakdown and every function above either strict cap, followed by at most 40 warning-only examples; delta output remains bounded to 40 candidates. No extra workflows, dependencies or application changes.

First function inventory (PR #1270, Actions run 48138177004, 8 December 2026): 1,719/1,719 parsed files, 9,193 functions, 929 review candidates, 232 above candidate caps, 0 parse gaps, 2,552 opaque macro invocations. Function length >60/>100: 230/58; syntactic complexity >10/>20: 906/224. Do not equate exceeding a threshold with a defect or enforce all existing debt at once.

## Weekly Actions budget audit

`.github/scripts/ci-run-budget.cjs` runs only during the existing Monday `Branch hygiene` scheduled audit or manual `audit` dispatch. It fetches GitHub Actions metadata newest-first until the seven-day boundary (up to 12 pages / 1,200 runs), explicitly warning if the cap prevents full coverage. Completed skipped workflow events count as triggered, but not as non-skipped CI workload. Output goes to the workflow's step summary. Its step is explicitly `continue-on-error`; a metrics API outage must not block branch hygiene.

- Record **median and p90 wall-clock duration** for `Application checks` and busiest workflows; flag p90 above 10 min or median above 8 min with >=10 observations.
- Record **triggered distinct workflows** separately from **non-skipped distinct workflows** and **raw run count** (including repeated/cancelled) per PR branch/SHA; flag p90 non-skipped workflow fan-out greater than 3 after >=10 sampled revisions.
- Track failures/cancellations/skips separately. Cancellations are excluded from duration medians but retained in non-skipped fan-out as an upper bound (some may have been cancelled before starting a runner); completed skipped workflows are excluded from non-skipped fan-out.
- Do not sum concurrent workflow durations and call that a PR's critical path. The timestamps include queue latency and do **not** measure billed runner-minutes or exact runner queue delays.

## Avoid needless overhead

PR #50 already adds cancellation of superseded `Main PR gate` runs and makes full Core paired performance workflows selective: `perf/*` or `perf(...)`/`perf:` PR titles or `perf-ci` label. Ordinary code PRs should not trigger both heavy Core benchmarks. Dedicated security, platform and release workflows remain separate and must not be weakened.

No new workflow file or required branch status check is introduced for this monitoring. Maintain the existing full Rust workspace plus `sync-engine` tests in `Main PR gate`.

## After observation

Collect at least 1-2 weeks of data, identify the slowest job steps and redundant builds, then decide which remaining advisory budgets deserve hard enforcement. Evaluate compiler-resolved fan-in, dependency fan-out and cycles; do not make heuristic text matching a blocking dependency-graph check. Do not claim reduced real-world runner cost until after-versus-before data is available.

The existing `Branch hygiene` push-on-main path filter also executes the read-only telemetry step after changes to the analyzer or hygiene workflow, to smoke-test authenticated GitHub Actions API access immediately after merge. No extra workflow is created.
