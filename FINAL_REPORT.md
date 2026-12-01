# Braid — final report

Repository: <https://github.com/BViganotti/braid>
Date: 2026-12-01
Final history: **102 commits including this report**
Status: Definition of Done satisfied; see the checklist below.

Braid is a local browser parser-generator and grammar workbench built with
Rust stable and the standard library only. It implements a grammar DSL,
Earley parsing with a bounded derivation forest and ambiguity witnesses,
canonical LR(1) construction with LALR kernel merge and visible conflict
resolution, sandboxed AST actions, incremental tokenization, bounded error
recovery, and an embedded loopback Studio with its own JSON, HTTP and SSE.

## Definition of Done

| # | Requirement | Evidence |
|---:|---|---|
| 1 | `cargo build --release` succeeds with zero warnings | Final release build: success, 0 warnings |
| 2 | `cargo test` and `cargo test --release` pass | 335 passed, 0 failed in both profiles |
| 3 | PLAN acceptance tests pass | 100-grammar suite, clean-table agreement, identical ASTs for unambiguous parses, real ambiguity witnesses, recovery truthfulness, deterministic analysis |
| 4 | 1,000 malformed inputs fail cleanly, never panic | `malformed.rs`: 1,000 malformed token streams + 1,000 malformed grammar strings |
| 5 | Browser Studio demo works via Playwright | `tests/studio_e2e.mjs`: JSON → calc → malformed recovery → JSON incremental; passes with zero external requests |
| 6 | README, docs, CHANGELOG, LICENSE, LIMITATIONS, FINAL_REPORT | Present in the repository |
| 7 | FINAL_REPORT lists LOC, commits, tests, coverage, benchmarks, gaps | This report |
| 8 | Committed and pushed | Public repository at the URL above |
| 9 | No external crate, no CI, not CLI-only | Zero registry dependencies, no `.github/workflows`, Studio is the product surface |

## Lines of code

Measured with `wc -l` over tracked text files.

| Area | LOC |
|---|---:|
| `braid-grammar` | 4,663 |
| `braid-earley` | 1,376 |
| `braid-lalr` | 2,138 |
| `braid-ast` | 1,209 |
| `braid-incr` | 1,135 |
| `braid-studio` (Rust) | 3,172 |
| **Product Rust total** | **13,693** |
| Embedded UI (HTML/CSS/JS) | 1,814 |
| **Product + UI** | **15,507** |
| Conformance/fuzz/bench crates | 5,038 |
| Rust total | 18,731 |
| Documentation (root + docs) | 2,346 |
| Embedded examples + fixtures | 182 |
| **All tracked text** | **23,473** |

The product Rust plus original UI is 15.5k LOC, inside the PLAN's 14–16k
product target. The repository as a whole is larger because the conformance
suite, deterministic fuzzer, benchmark harness and documentation are counted
too. Nothing was padded to reach a number; the extra LOC are executable tests,
malformed-input corpora, measurement code and reference implementations.

## Commits

**102 commits**, one vertical slice at a time, grouped as:

- P0 scaffold: workspace, license, Makefile, spans, diagnostics.
- P1 grammar: DSL lexer, regex NFA, scanner, resolver, precedence, actions,
  validation, examples.
- P2 Earley: chart, nullable completion, forest, ambiguity witnesses, cycles,
  limits, tree/span invariants.
- P3 LALR: FIRST/FOLLOW, LR items, canonical LR(1), LALR merge, tables,
  precedence resolution, conflict reporting, deterministic parser.
- P4 AST/incremental: action evaluation, visitors, JSON, reconstruction,
  incremental tokenization, cached parses, recovery.
- P5 Studio: JSON, HTTP, SSE, auth, analysis pipeline, embedded UI, launcher.
- P6 hardening: 100 grammars, agreement, malformed corpora, determinism,
  incremental/recovery/limits/property tests, fuzzing, benchmarks, Playwright,
  documentation and final verification.

Every commit was expected to build and test; the final gate was re-run on the
delivered tree.

## Tests

```text
cargo test             -> 335 passed, 0 failed
cargo test --release   -> 335 passed, 0 failed
```

There are 29 integration test binaries plus unit tests in every crate.

Coverage of important behaviors:

- 100 generated grammars in five families: 40 layered expressions, 20
  precedence-ambiguous expressions, 20 lists, 10 records, 10 statements.
- 1,000 malformed token streams rejected by Earley and LALR without panic.
- 1,000 random grammar strings through lexing, resolution, table construction,
  parsing and recovery without panic.
- Earley/LALR agreement on every clean table (at least 700 input checks).
- Identical ASTs from Earley and LALR for unambiguous grammars.
- AST token and JSON round-trips.
- Real ambiguity witness pairs with identical token sequences.
- Cyclic/truncated ambiguity honesty.
- Incremental tokenization equals a full scan after generated edits.
- Recovery success backed by a complete reparsed token stream.
- Deterministic analysis/tables/trees/ASTs.
- Resource limits across all layers.
- Headless Studio auth, SSE, report schema, concurrency and incremental API.
- Independent regex reference and finite-derivation parser reference.

### Coverage

`cargo llvm-cov --summary-only`:

```text
TOTAL  16623 lines  1673 missed  89.94% lines
         912 functions  91 missed  90.02% functions
       10070 regions  1115 missed  88.93% regions
```

Coverage is from the Rust test suite. The UI is covered by Playwright, which
`llvm-cov` does not instrument. Binary `main` functions and some defensive
error paths account for much of the remainder. This is measured coverage, not
an estimate.

## Benchmarks

`cargo run --release -p braid-bench` on Apple M1 Max, macOS aarch64,
`rustc 1.99.1`, release profile:

| Workload | Iterations | ns/op | Detail |
|---|---:|---:|---|
| grammar/compile-calc | 500 | 19,528 | 753 bytes |
| grammar/compile-json | 500 | 33,439 | 1,175 bytes |
| scan/layered-expression | 2,000 | 170,399 | 399 tokens |
| scan/json | 2,000 | 2,863,650 | 6,605 tokens, 16,291 bytes |
| earley/parse-layered-expression | 500 | 587,851 | 399 tokens |
| lalr/build-layered | 500 | 45,206 | 12 states |
| lalr/parse-layered-expression | 1,000 | 25,273 | 399 tokens |
| ast/build+json | 500 | 3,110,242 | 6,605 tokens |
| incremental/small-tail-edit | 2,000 | 213,664 | 16,291 bytes |

These are wall-clock measurements on this machine, not portable claims. The
harness warms up once before timing and reports the mean. See
`docs/benchmarks.md` for workload definitions.

## Fuzzing

`cargo run --release -p braid-fuzz -- --iterations 20000`:

```json
{"iterations":20000,"grammars_compiled":10163,"tables_built":10163,
 "earley_accepted":1065,"earley_rejected":9098,"lalr_accepted":922,
 "recovered":1494,"incremental_checks":12000}
```

No panic. Every recovered result was re-parsed before being counted. The
campaign mutates both valid grammar templates and arbitrary grammar text, then
checks parser agreement, token coverage, AST size, recovery truthfulness and
incremental equality.

## Browser Studio

`tests/studio_e2e.mjs` starts the release binary on loopback, drives Chromium,
and asserted:

- example picker loads five embedded grammars;
- JSON analysis produces 43 token rows, a clean LALR table and a 18-state
  automaton on the calculator example;
- conflict cards show `shift/reduce` with precedence explanations;
- exactly two ambiguity witness trees are rendered;
- malformed input reaches recovery with edits or an honest failure;
- incremental tokenization shows a full-scan verification badge;
- `braid-analysis.json` exports the complete report;
- `braid-ast.json` exports the AST with the expected root/object child;
- no external request, console error or page error occurs.

Final E2E result:

```json
{"ok":true,"title":"Braid — grammar workbench","tokenRows":43,
 "states":18,"witnessTrees":2,"screenshot":"target/e2e/studio.png"}
```

## Acceptance criteria from PLAN

- **Build zero warnings, tests pass.** Yes.
- **Earley/LALR agreement and AST round-trip.** Yes on clean tables and
  token-preserving fixtures; conflicted tables refuse cells and are excluded
  from agreement by design.
- **Ambiguity witnesses and error recovery.** Yes, with real forest
  derivations and reparsed recovery.
- **Studio runs the full flow.** Yes, verified in Chromium.
- **No external crates/parser generator/CI/CLI-only product.** Yes.

## Gaps and limits

The complete list is in `LIMITATIONS.md`. The important ones:

- Incremental parsing is token-incremental; the parser runs fully after a
  change. AST node reuse and incremental charts are not implemented.
- Earley forests are enumerated within bounds. Infinite unit ambiguity is
  truncated and labeled; ambiguity counts are counts of discovered ambiguous
  spans, not a mathematical cardinality.
- LALR uses canonical LR(1) + kernel merge with fixed state/item/cell bounds.
  It does not implement IELR or Pager's algorithm. Reduce/reduce conflicts are
  never auto-resolved; non-assoc chains are refused.
- Precedence changes LALR tables, not Earley's ambiguity report.
- The regex engine is a deliberate subset: no anchors, backreferences,
  lookaround or Unicode property classes; repeats cap at 255; `.` includes
  newline.
- Semantic actions are a sandboxed data language; there is no user code
  execution, native parser export or code generation.
- Recovery is bounded token-level repair; lexical errors are not repaired.
- The HTTP server is minimal: loopback only, one request per connection, no
  keep-alive/chunked/TLS/HTTP2, SSE is one-way.
- Token fallback on platforms without `/dev/urandom` is not cryptographic.
- Browser line/column counts Unicode scalars, not display width.
- No persistence; the Studio is not a project database.
- No CI by requirement; the local commands are the gate.
- Playwright and Chromium are development-only tools, not shipped.
- Benchmarks are single-machine wall-clock observations.

## Reproduce

```sh
cargo build --release
cargo test
cargo test --release
cargo run --release -p braid-fuzz -- --iterations 20000
cargo run --release -p braid-bench
cargo build --release -p braid-studio
NODE_PATH="<playwright node_modules>" node tests/studio_e2e.mjs
cargo run --release -p braid-studio -- --check --port 0
```

The repository is committed and pushed; no CI workflow exists.
