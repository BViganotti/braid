# Verification record

Snapshot taken for the final delivery build. Numbers are reproduced from the
commands shown; they are not ported from another machine.

Environment: Apple M1 Max, macOS (aarch64), `rustc 1.99.1
(58cf8f9c3 2026-10-13)`, release profile with thin LTO.

## Build

```sh
cargo build --release
```

Result: success, **0 warnings**.

## Tests

```sh
cargo test
cargo test --release
```

Result: **335 passed, 0 failed** in both profiles.

The suite includes unit tests in every crate plus 29 integration test binaries.
The conformance crate generates exactly 100 grammars and runs agreement,
AST/JSON, ambiguity, malformed-input, recovery, determinism, limits,
tree-property, scanner, regex-reference, parser-reference and Studio-protocol
checks.

Specific guarantees exercised:

- 1,000 malformed token streams rejected by both parsers without panic;
- 1,000 random grammar strings through grammar/table/parser/recovery without
  panic;
- 20 generated precedence grammars with real witness pairs;
- 100 clean-table Earley/LALR agreement checks (>= 700 individual inputs);
- AST token and JSON round-trips;
- incremental tokenization equality with full scans;
- recovery accepted only after a complete repaired parse;
- headless Studio auth, SSE, concurrency and report schema;
- no external requests in the Playwright browser run.

## Coverage

```sh
cargo llvm-cov --summary-only
```

Result:

```text
TOTAL  16641 lines  1671 missed  89.96% lines
         912 functions  90 missed  90.13% functions
       10072 regions  1113 missed  88.95% regions
```

The remaining uncovered lines are concentrated in binary entry points
(`braid`/`braid-fuzz`/`braid-bench` mains), defensive error branches and a few
release-only display paths. The browser UI is exercised by Playwright, not by
`llvm-cov`.

## Fuzzing

```sh
cargo run --release -p braid-fuzz -- --iterations 20000
```

```json
{"iterations":20000,"grammars_compiled":10163,"tables_built":10163,
 "earley_accepted":1065,"earley_rejected":9098,"lalr_accepted":922,
 "recovered":1494,"incremental_checks":12000}
```

No panic occurred. Every "recovered" result was re-parsed before being counted.

## Benchmarks

```sh
cargo run --release -p braid-bench
```

```text
grammar/compile-calc                          500          19528 ns/op  753 bytes
grammar/compile-json                          500          33439 ns/op  1175 bytes
scan/layered-expression                      2000         170399 ns/op  399 tokens
scan/json                                    2000        2863650 ns/op  6605 tokens, 16291 bytes
earley/parse-layered-expression               500         587851 ns/op  399 tokens
lalr/build-layered                            500          45206 ns/op  12 states
lalr/parse-layered-expression                1000          25273 ns/op  399 tokens
ast/build+json                                500        3110242 ns/op  6605 tokens
incremental/small-tail-edit                  2000         213664 ns/op  16291 bytes
```

These are wall-clock observations, not portable performance claims. See
`docs/benchmarks.md` for the workload definitions.

## Browser end-to-end

```sh
cargo build --release -p braid-studio
NODE_PATH=<path to playwright> node tests/studio_e2e.mjs
```

Result:

```json
{
  "ok": true,
  "title": "Braid — grammar workbench",
  "tokenRows": 43,
  "states": 18,
  "witnessTrees": 2,
  "screenshot": "target/e2e/studio.png"
}
```

The script also asserts:

- exported `braid-analysis.json` contains a valid JSON report;
- exported `braid-ast.json` has the expected root and object child;
- conflict cards show shift/reduce and precedence explanations;
- ambiguity shows exactly two witness trees;
- recovery shows edits or an honest failure;
- incremental tokenization displays "verified against full scan";
- no external requests, console errors or page errors occurred.

## Definition-of-done mapping

1. Release build zero warnings — verified above.
2. Debug and release tests — 335/335 both.
3. PLAN acceptance — 100 grammars, agreement, AST round-trip, ambiguity
   witnesses, recovery and Studio flow are test-covered.
4. 1,000 malformed inputs — pass; no panics.
5. Browser Studio via Playwright — pass.
6. Documentation set — README, docs, changelog, license, limitations, report.
7. FINAL_REPORT — present.
8. Committed and pushed to `BViganotti/braid`.
9. No external crates, no CI, not CLI-only — enforced by manifests, workspace
   checks and the Studio being the product surface.
